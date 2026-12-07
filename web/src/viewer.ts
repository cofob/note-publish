// Share viewer: decryption of encrypted shares and progressive enhancement of rendered notes.
import { tokenizeBashCommand } from "@cofob2/design-system-css";
import { decrypt, deriveKeys, type ShareKeys } from "./crypto";
import { CONCURRENCY, isNote, pool } from "./publish";

interface FileEntry {
  path: string;
  id: string;
  mime: string;
}

interface Manifest {
  title: string;
  index: string;
  files: FileEntry[];
  links: Record<string, Record<string, string>>;
}

const td = new TextDecoder();
const secret = () => location.hash.slice(1);

/** Append the key fragment to links that stay inside an encrypted share. */
export function keepKeyInLinks(root: ParentNode, prefix?: string) {
  const key = secret();
  if (!key) return;
  const selector = prefix ? `a[href^="${prefix}"], a[data-keep-key]` : "a[data-keep-key]";
  for (const a of root.querySelectorAll<HTMLAnchorElement>(selector)) {
    const url = new URL(a.href, location.href);
    url.hash = key;
    a.href = url.toString();
  }
}

export async function fetchBytes(url: string): Promise<Uint8Array<ArrayBuffer>> {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${url}: ${res.status}`);
  return new Uint8Array(await res.arrayBuffer());
}

export async function loadRender() {
  const wasm = await import("./wasm/note_publish_render.js");
  const { default: wasmUrl } = await import("./wasm/note_publish_render_bg.wasm" as string, {
    with: { type: "file" },
  });
  await wasm.default({ module_or_path: wasmUrl });
  return wasm;
}

async function loadManifest(keys: ShareKeys, base: string): Promise<Manifest> {
  return JSON.parse(td.decode(await decrypt(keys, await fetchBytes(`${base}/-/manifest`))));
}

const stripMd = (id: string) => id.replace(/\.md$/i, "");
const baseName = (path: string) => stripMd(path.split("/").pop() ?? path);

async function noteText(keys: ShareKeys, base: string, m: Manifest, path: string): Promise<string> {
  const entry = m.files.find((f) => f.path === path);
  if (!entry) return "";
  return td.decode(await decrypt(keys, await fetchBytes(`${base}/-/f/${encodeURIComponent(entry.id)}`)));
}

export async function initEncrypted() {
  const key = secret();
  if (!key) throw new Error("missing key");
  const keys = await deriveKeys(key);
  const render = await loadRender();
  const diff = document.getElementById("np-diff");
  if (diff) return renderDiff(keys, render, diff);

  const article = document.getElementById("np-note")!;
  const base = article.dataset.base!;
  const m = await loadManifest(keys, base);
  const manifestJson = JSON.stringify(m);
  const rest = decodeURIComponent(location.pathname.slice(base.length).replace(/^\//, ""));
  const entry = rest ? m.files.find((f) => stripMd(f.id) === rest) : m.files.find((f) => f.path === m.index);
  if (!entry) throw new Error("note not found");

  // Load the note and the notes it transcludes.
  const notes: Record<string, string> = {};
  let queue = [entry.path];
  for (let depth = 0; depth < 4 && queue.length; depth++) {
    const next: string[] = [];
    for (const p of queue) {
      if (p in notes) continue;
      notes[p] = await noteText(keys, base, m, p);
      next.push(...render.noteDeps(manifestJson, p, notes[p]));
    }
    queue = next;
  }

  article.innerHTML = render.renderNote(manifestJson, base, entry.path, notes);
  const title = entry.path === m.index ? m.title : baseName(entry.path);
  document.getElementById("np-title")!.textContent = title;
  document.title = `${title} · ${document.title.split(" · ").pop()}`;
  buildTree(m, base, entry.path);
  await decryptAssets(keys, base, m, article);
  initDownloads(
    async () => ({ manifest: m, read: async (f) => decrypt(keys, await fetchBytes(fileUrl(base, f.id))) }),
    entry.id,
  );
  keepKeyInLinks(document, base.replace(/\/-\/v\/\d+$/, ""));
  enhanceNote(article);
}

function noteUrl(m: Manifest, base: string, f: FileEntry) {
  return f.path === m.index ? base : `${base}/${stripMd(f.id).split("/").map(encodeURIComponent).join("/")}`;
}

function buildTree(m: Manifest, base: string, current: string) {
  const notes = m.files.filter((f) => /\.md$/i.test(f.path)).sort((a, b) => a.path.localeCompare(b.path));
  if (notes.length < 2) return;
  const tree = document.getElementById("np-tree")!;
  const list = tree.querySelector("ul")!;
  const folders = new Set<string>();
  for (const f of notes) {
    const parts = f.path.split("/");
    for (let d = 1; d < parts.length; d++) {
      const folder = parts.slice(0, d).join("/");
      if (folders.has(folder)) continue;
      folders.add(folder);
      const li = document.createElement("li");
      li.style.setProperty("--depth", String(d - 1));
      li.innerHTML = `<span class="np-tree-folder"></span>`;
      li.firstElementChild!.textContent = parts[d - 1];
      list.append(li);
    }
    const li = document.createElement("li");
    li.style.setProperty("--depth", String(parts.length - 1));
    const a = document.createElement("a");
    a.className = "cf-link" + (f.path === current ? " is-active" : "");
    a.href = noteUrl(m, base, f);
    a.textContent = baseName(f.path);
    li.append(a);
    list.append(li);
  }
  tree.hidden = false;
}

async function decryptAssets(keys: ShareKeys, base: string, m: Manifest, root: HTMLElement) {
  const byId = new Map(m.files.map((f) => [f.id, f]));
  await Promise.all(
    [...root.querySelectorAll<HTMLElement>("[data-asset]")].map(async (el) => {
      const f = byId.get(el.dataset.asset!);
      if (!f) return;
      const plain = await decrypt(keys, await fetchBytes(`${base}/-/f/${encodeURIComponent(f.id)}`));
      const url = URL.createObjectURL(new Blob([plain], { type: f.mime }));
      if (el instanceof HTMLAnchorElement) el.href = url;
      else el.setAttribute("src", url);
    }),
  );
}

async function renderDiff(keys: ShareKeys, render: Awaited<ReturnType<typeof loadRender>>, el: HTMLElement) {
  const slugBase = `/s/${el.dataset.slug}`;
  const [a, b] = [el.dataset.a!, el.dataset.b!].map((n) => `${slugBase}/-/v/${n}`);
  const [ma, mb] = await Promise.all([loadManifest(keys, a), loadManifest(keys, b)]);
  const paths = [...new Set([...ma.files, ...mb.files].map((f) => f.path).filter((p) => /\.md$/i.test(p)))].sort();
  el.innerHTML = "";
  for (const p of paths) {
    const [ta, tb] = await Promise.all([noteText(keys, a, ma, p), noteText(keys, b, mb, p)]);
    if (ta === tb) continue;
    const section = document.createElement("section");
    section.className = "cf-stack np-diff-file";
    const h = document.createElement("h2");
    h.className = "cf-heading";
    h.dataset.level = "2";
    h.textContent = p;
    section.append(h);
    section.insertAdjacentHTML("beforeend", render.diffHtml(ta, tb));
    el.append(section);
  }
  if (!el.children.length) el.innerHTML = `<div class="cf-empty-state">No text changes between these versions.</div>`;
}

/** Math, diagrams, syntax highlighting, foldable callouts and copy buttons. */
export async function enhanceNote(root: HTMLElement) {
  for (const callout of root.querySelectorAll<HTMLElement>(".callout")) {
    const fold = callout.dataset.calloutFold;
    if (fold === "none" || !fold) continue;
    callout.dataset.collapsed = String(fold === "collapsed");
    const title = callout.querySelector<HTMLElement>(".callout-title");
    title?.setAttribute("role", "button");
    title?.setAttribute("tabindex", "0");
    const toggle = () => (callout.dataset.collapsed = String(callout.dataset.collapsed !== "true"));
    title?.addEventListener("click", toggle);
    title?.addEventListener("keydown", (e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), toggle()));
  }

  for (const pre of root.querySelectorAll<HTMLPreElement>("pre:not(.diff)")) {
    const code = pre.querySelector("code");
    if (!code || code.classList.contains("language-mermaid")) continue;
    // Same markup as the design system CodeBlock: toolbar with language and copy button.
    const language = [...code.classList].find((c) => c.startsWith("language-"))?.slice(9) ?? "";
    code.setAttribute("data-cf-copy-source", "");
    pre.classList.add("cf-code-block__pre");
    pre.tabIndex = 0;
    const wrap = document.createElement("div");
    wrap.className = "cf-code-block";
    wrap.setAttribute("data-cf-copy-scope", "");
    if (language) wrap.dataset.language = language;
    wrap.innerHTML = `<div class="cf-code-block__toolbar"><span class="cf-code-block__language"></span><button type="button" class="cf-code-copy" data-cf-copy-button><span data-cf-copy-label>Copy</span></button></div>`;
    wrap.querySelector(".cf-code-block__language")!.textContent = language;
    pre.replaceWith(wrap);
    wrap.append(pre);
  }

  const math = root.querySelectorAll<HTMLElement>("[data-math-style]");
  if (math.length) {
    const { default: katex } = await import("katex");
    for (const el of math) {
      katex.render(el.textContent ?? "", el, {
        displayMode: el.dataset.mathStyle === "display",
        output: "mathml",
        throwOnError: false,
      });
    }
  }

  const diagrams = root.querySelectorAll<HTMLElement>("code.language-mermaid");
  if (diagrams.length) {
    const { default: mermaid } = await import("mermaid");
    const dark = document.documentElement.dataset.theme === "dark";
    mermaid.initialize({ startOnLoad: false, securityLevel: "strict", theme: dark ? "dark" : "default" });
    const nodes = [...diagrams].map((code) => {
      const div = document.createElement("div");
      div.className = "mermaid";
      div.textContent = code.textContent;
      code.closest("pre")!.replaceWith(div);
      return div;
    });
    await mermaid.run({ nodes });
  }

  await highlight(root);
}

const SHELL = new Set(["bash", "sh", "shell", "zsh", "fish", "console", "terminal", "shellscript"]);

/**
 * Syntax highlighting in the design system palette. Shell code uses the design system Bash
 * tokenizer (`.cf-syntax-token`); other languages use highlight.js, auto-detected when the
 * block has no language.
 */
async function highlight(root: HTMLElement) {
  const blocks = [...root.querySelectorAll<HTMLElement>(".cf-code-block code")];
  const rest: HTMLElement[] = [];
  for (const code of blocks) {
    const language = [...code.classList].find((c) => c.startsWith("language-"))?.slice(9);
    if (!language || !SHELL.has(language)) {
      rest.push(code);
      continue;
    }
    code.replaceChildren(
      ...tokenizeBashCommand(code.textContent ?? "").map((t) => {
        if (t.kind === "plain") return document.createTextNode(t.value);
        const span = document.createElement("span");
        span.className = "cf-syntax-token";
        span.dataset.token = t.kind;
        span.textContent = t.value;
        return span;
      }),
    );
  }
  if (!rest.length) return;
  const { default: hljs } = await import("highlight.js/lib/common");
  for (const code of rest) {
    const language = [...code.classList].find((c) => c.startsWith("language-"))?.slice(9);
    if (language && hljs.getLanguage(language)) {
      hljs.highlightElement(code);
    } else if (!language) {
      const result = hljs.highlightAuto(code.textContent ?? "");
      if (result.relevance >= 7) code.innerHTML = result.value;
    }
  }
}

const fileUrl = (base: string, id: string) => `${base}/-/f/${id.split("/").map(encodeURIComponent).join("/")}`;

/** Files of the shown version: the manifest and a reader that returns plain bytes. */
type ShareFiles = () => Promise<{ manifest: Manifest; read: (f: FileEntry) => Promise<Uint8Array<ArrayBuffer>> }>;

/** Files of a plain share, loaded on first use. */
export function plainFiles(base: string): ShareFiles {
  return async () => ({
    manifest: JSON.parse(td.decode(await fetchBytes(`${base}/-/manifest`))),
    read: (f) => fetchBytes(fileUrl(base, f.id)),
  });
}

function save(blob: Blob, name: string) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = name;
  a.click();
  window.setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
}

const safeName = (name: string) => name.replace(/[\\/:*?"<>|]/g, "-").trim() || "note";

/** "Download .md" saves the shown note; "Download .zip" saves every file of the share. */
export function initDownloads(load: ShareFiles, noteId: string) {
  const box = document.getElementById("np-downloads");
  if (!box) return;
  box.hidden = false;
  box.addEventListener("click", async (e) => {
    const button = (e.target as HTMLElement).closest<HTMLButtonElement>("[data-download]");
    if (!button || button.disabled) return;
    const label = button.textContent;
    button.disabled = true;
    button.textContent = "Preparing…";
    try {
      const { manifest, read } = await load();
      if (button.dataset.download === "md") {
        const entry = manifest.files.find((f) => f.id === noteId);
        if (!entry) throw new Error("note not found");
        save(new Blob([await read(entry)], { type: "text/markdown" }), safeName(entry.path.split("/").pop()!));
      } else {
        const { zipSync } = await import("fflate");
        const files = await pool(manifest.files, CONCURRENCY, async (f) => [f.path, await read(f)] as const);
        // Text compresses well; media is already compressed, so it is stored.
        const zip = zipSync(Object.fromEntries(files.map(([path, data]) => [path, [data, { level: isNote(path) ? 6 : 0 }]])));
        save(new Blob([zip], { type: "application/zip" }), `${safeName(manifest.title)}.zip`);
      }
      button.textContent = label;
    } catch (err) {
      console.error(err);
      button.textContent = "Download failed";
    } finally {
      button.disabled = false;
    }
  });
}
