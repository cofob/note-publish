// End-to-end encrypted shares in the browser. An opened share (keys, manifest, WASM renderer,
// decrypted files) is cached for the session, so moving between its notes only decrypts the
// note itself.
import { decrypt, deriveKeys, type ShareKeys } from "./crypto";
import type { FileEntry, Manifest, TreeItem } from "./types";

const td = new TextDecoder();

export async function fetchBytes(url: string): Promise<Uint8Array<ArrayBuffer>> {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${url}: ${res.status}`);
  return new Uint8Array(await res.arrayBuffer());
}

export const fileUrl = (base: string, id: string) =>
  `${base}/-/f/${id.split("/").map(encodeURIComponent).join("/")}`;

let renderer: ReturnType<typeof importRenderer> | undefined;

async function importRenderer() {
  const wasm = await import("./wasm/note_publish_render.js");
  const { default: url } = await import("./wasm/note_publish_render_bg.wasm?url");
  await wasm.default({ module_or_path: url });
  return wasm;
}

/** The WASM markdown renderer, loaded once. */
export const loadRender = () => (renderer ??= importRenderer());

export interface EncryptedShare {
  keys: ShareKeys;
  render: Awaited<ReturnType<typeof importRenderer>>;
  base: string;
  manifest: Manifest;
  manifestJson: string;
  texts: Map<string, Promise<string>>;
  urls: Map<string, Promise<string>>;
}

const opened = new Map<string, Promise<EncryptedShare>>();

/** Open (or reuse) an encrypted share version. Key, renderer and manifest load in parallel. */
export function openEncrypted(base: string, secret: string): Promise<EncryptedShare> {
  const id = `${base}#${secret}`;
  if (!opened.has(id)) {
    const open = async () => {
      const keys = deriveKeys(secret);
      const render = loadRender();
      const bytes = fetchBytes(`${base}/-/manifest`);
      const k = await keys;
      const manifest: Manifest = JSON.parse(td.decode(await decrypt(k, await bytes)));
      return {
        keys: k,
        render: await render,
        base,
        manifest,
        manifestJson: JSON.stringify(manifest),
        texts: new Map(),
        urls: new Map(),
      };
    };
    const promise = open();
    promise.catch(() => opened.delete(id));
    opened.set(id, promise);
  }
  return opened.get(id)!;
}

export function decryptFile(e: EncryptedShare, id: string): Promise<Uint8Array<ArrayBuffer>> {
  return fetchBytes(fileUrl(e.base, id)).then((bytes) => decrypt(e.keys, bytes));
}

function cachedText(e: EncryptedShare, f: FileEntry): Promise<string> {
  if (!e.texts.has(f.id)) e.texts.set(f.id, decryptFile(e, f.id).then((b) => td.decode(b)));
  return e.texts.get(f.id)!;
}

function cachedUrl(e: EncryptedShare, f: FileEntry): Promise<string> {
  if (!e.urls.has(f.id)) {
    e.urls.set(f.id, decryptFile(e, f.id).then((b) => URL.createObjectURL(new Blob([b], { type: f.mime }))));
  }
  return e.urls.get(f.id)!;
}

const stripMd = (id: string) => id.replace(/\.md$/i, "");
export const baseName = (path: string) => stripMd(path.split("/").pop() ?? path);

export function noteUrl(m: Manifest, base: string, f: FileEntry) {
  return f.path === m.index ? base : `${base}/${stripMd(f.id).split("/").map(encodeURIComponent).join("/")}`;
}

/** Rendered note at `pathname`. Asset sources are left out; `lazyAssets` fills them in. */
export async function encryptedNote(e: EncryptedShare, pathname: string) {
  const m = e.manifest;
  const rest = decodeURIComponent(pathname.slice(e.base.length).replace(/^\//, ""));
  const entry = rest ? m.files.find((f) => stripMd(f.id) === rest) : m.files.find((f) => f.path === m.index);
  if (!entry) throw new Error("note not found");

  // The note and the notes it transcludes, one level at a time, each level in parallel.
  const notes: Record<string, string> = {};
  let queue = [entry.path];
  for (let depth = 0; depth < 4 && queue.length; depth++) {
    const level = [...new Set(queue)].filter((p) => !(p in notes));
    const texts = await Promise.all(
      level.map((p) => {
        const f = m.files.find((x) => x.path === p);
        return f ? cachedText(e, f) : Promise.resolve("");
      }),
    );
    level.forEach((p, i) => (notes[p] = texts[i]));
    queue = level.flatMap((p) => e.render.noteDeps(e.manifestJson, p, notes[p]));
  }

  // Parse in an inert template so the browser never fetches ciphertext as images.
  const template = document.createElement("template");
  template.innerHTML = e.render.renderNote(e.manifestJson, e.base, entry.path, notes);
  for (const el of template.content.querySelectorAll<HTMLElement>("[data-asset]")) {
    el.removeAttribute(el instanceof HTMLAnchorElement ? "href" : "src");
  }
  const title = entry.path === m.index ? m.title : baseName(entry.path);
  return { entry, title, html: template.innerHTML };
}

export function encryptedTree(e: EncryptedShare): TreeItem[] {
  const m = e.manifest;
  const notes = m.files.filter((f) => /\.md$/i.test(f.path)).sort((a, b) => a.path.localeCompare(b.path));
  if (notes.length < 2) return [];
  const items: TreeItem[] = [];
  const folders = new Set<string>();
  for (const f of notes) {
    const parts = f.path.split("/");
    for (let d = 1; d < parts.length; d++) {
      const folder = parts.slice(0, d).join("/");
      if (folders.has(folder)) continue;
      folders.add(folder);
      items.push({ name: parts[d - 1], href: "", depth: d - 1, folder: true });
    }
    items.push({ name: baseName(f.path), href: noteUrl(m, e.base, f), depth: parts.length - 1, folder: false });
  }
  return items;
}

/**
 * Decrypt media when it comes near the viewport and file links when clicked, so the first
 * screen does not wait for every attachment. Returns a cleanup function.
 */
export function lazyAssets(e: EncryptedShare, root: HTMLElement): () => void {
  const byId = new Map(e.manifest.files.map((f) => [f.id, f]));
  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        observer.unobserve(entry.target);
        const el = entry.target as HTMLElement;
        const f = byId.get(el.dataset.asset!);
        if (f) cachedUrl(e, f).then((url) => el.setAttribute("src", url));
      }
    },
    { rootMargin: "1000px 0px" },
  );
  for (const el of root.querySelectorAll<HTMLElement>("[data-asset]")) {
    if (!(el instanceof HTMLAnchorElement)) {
      observer.observe(el);
      continue;
    }
    el.href = "#";
    el.setAttribute("data-sveltekit-reload", "");
    el.addEventListener("click", async (event) => {
      if (el.dataset.ready) return;
      event.preventDefault();
      const f = byId.get(el.dataset.asset!);
      if (!f) return;
      el.href = await cachedUrl(e, f);
      el.dataset.ready = "1";
      el.click();
    });
  }
  return () => observer.disconnect();
}

/** Text changes between two versions of an encrypted share. */
export async function encryptedDiff(slug: string, secret: string, a: number, b: number) {
  const [ea, eb] = await Promise.all([a, b].map((n) => openEncrypted(`/s/${slug}/-/v/${n}`, secret)));
  const paths = [...new Set([...ea.manifest.files, ...eb.manifest.files].map((f) => f.path).filter((p) => /\.md$/i.test(p)))].sort();
  const text = (e: EncryptedShare, p: string) => {
    const f = e.manifest.files.find((x) => x.path === p);
    return f ? cachedText(e, f) : Promise.resolve("");
  };
  const out: { path: string; html: string }[] = [];
  for (const p of paths) {
    const [ta, tb] = await Promise.all([text(ea, p), text(eb, p)]);
    if (ta !== tb) out.push({ path: p, html: ea.render.diffHtml(ta, tb) });
  }
  return out;
}
