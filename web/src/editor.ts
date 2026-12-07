// Web editor: write a note with attachments and publish it as a new share or a new version.
import { decrypt, deriveKeys, fromBase64Url, newSecret, type ShareKeys } from "./crypto";
import { excerpt, ogImage } from "./og";
import { isNote, publishVersion, type KeptFile, type Manifest, type Transport, type VersionFile } from "./publish";
import { enhanceNote, fetchBytes, loadRender } from "./viewer";

const te = new TextEncoder();
const td = new TextDecoder();
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T | null;

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const binary = body instanceof ArrayBuffer;
  const res = await fetch(path, {
    method,
    credentials: "same-origin",
    headers: binary ? { "content-type": "application/octet-stream" } : { "content-type": "application/json" },
    body: binary ? body : body === undefined ? undefined : JSON.stringify(body),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ error: `HTTP ${res.status}` }));
    throw new Error(err.error ?? `HTTP ${res.status}`);
  }
  return res.status === 204 ? (undefined as T) : res.json();
}

const api: Transport = {
  prepare: (id, files) => call("POST", `/api/shares/${id}/versions/prepare`, { files }),
  upload: (sha, data) => call("PUT", `/api/blobs/${sha}`, data),
  commit: (id, files, message, title) => call("POST", `/api/shares/${id}/versions`, { files, message, title }),
};

/** Attachment in the editor: a new local file or a file kept from the previous version. */
type Attachment = { path: string; file: File } | { path: string; kept: KeptFile };

const mimeOf = (a: Attachment) => ("file" in a ? a.file.type || "application/octet-stream" : a.kept.entry.mime);

/** Secret from `#key` or from a pasted share link. */
function secretFrom(text: string): string | undefined {
  const key = text.includes("#") ? text.slice(text.indexOf("#") + 1) : text;
  try {
    return fromBase64Url(key.trim()).length === 32 ? key.trim() : undefined;
  } catch {
    return undefined;
  }
}

export async function initEditor(form: HTMLFormElement) {
  const d = form.dataset;
  // Set after the first publish of a new note, so the next publish adds a version.
  let shareId = d.shareId ? Number(d.shareId) : undefined;
  let slug = d.slug;
  let publishedIndex: string | undefined;
  const encrypted = d.encrypted === "true";
  const title = $<HTMLInputElement>("np-title")!;
  const text = $<HTMLTextAreaElement>("np-text")!;
  const status = $<HTMLElement>("np-status")!;
  const list = $<HTMLUListElement>("np-file-list")!;
  const attachments: Attachment[] = [];
  let manifest: Manifest | undefined;
  let secret = encrypted ? secretFrom(location.hash.slice(1)) : undefined;
  let keys: ShareKeys | undefined;

  const renderList = () => {
    list.replaceChildren(
      ...attachments.map((a, i) => {
        const li = document.createElement("li");
        li.className = "np-file";
        const code = document.createElement("code");
        code.textContent = `![[${a.path}]]`;
        const remove = document.createElement("button");
        remove.type = "button";
        remove.className = "cf-button";
        remove.dataset.variant = "ghost";
        remove.textContent = "Remove";
        remove.onclick = () => (attachments.splice(i, 1), renderList());
        li.append(code, remove);
        return li;
      }),
    );
  };

  const addFiles = (files: FileList | File[]) => {
    for (const file of files) {
      const taken = new Set(attachments.map((a) => a.path));
      let path = file.name;
      for (let n = 1; taken.has(path) || isNote(path); n++) path = file.name.replace(/(\.[^.]*)?$/, ` ${n}$1`);
      attachments.push({ path, file });
    }
    renderList();
  };

  const input = $<HTMLInputElement>("np-files")!;
  input.addEventListener("change", () => (addFiles(input.files ?? []), (input.value = "")));
  const drop = $<HTMLElement>("np-drop")!;
  drop.addEventListener("dragover", (e) => e.preventDefault());
  drop.addEventListener("drop", (e) => {
    e.preventDefault();
    addFiles(e.dataTransfer?.files ?? []);
  });

  const toggle = $<HTMLInputElement>("np-encrypt");
  toggle?.addEventListener("change", () => {
    toggle.closest(".cf-switch")!.setAttribute("data-state", toggle.checked ? "checked" : "unchecked");
  });

  /** Load the latest version of an existing note share into the editor. */
  const load = async () => {
    if (!shareId || !d.latest) return;
    if (encrypted) {
      if (!secret) {
        const field = $<HTMLElement>("np-key-field")!;
        field.hidden = false;
        status.textContent = "Paste the share link to load the note.";
        await new Promise<void>((ok) =>
          $<HTMLInputElement>("np-key")!.addEventListener("input", function check(this: HTMLInputElement) {
            secret = secretFrom(this.value);
            if (secret) (this.removeEventListener("input", check), (field.hidden = true), ok());
          }),
        );
      }
      keys = await deriveKeys(secret!);
    }
    const base = `/s/${slug}`;
    const open = async (bytes: Uint8Array<ArrayBuffer>) => (keys ? decrypt(keys, bytes) : bytes);
    manifest = JSON.parse(td.decode(await open(await fetchBytes(`${base}/-/manifest`)))) as Manifest;
    const files = await call<VersionFile[]>("GET", `/api/shares/${shareId}/versions/${d.latest}/files`);
    for (const entry of manifest.files) {
      const file = files.find((f) => f.path === entry.id);
      if (entry.path === manifest.index) {
        text.value = td.decode(await open(await fetchBytes(`${base}/-/f/${encodeURIComponent(entry.id)}`)));
      } else if (file) {
        attachments.push({ path: entry.path, kept: { entry, file } });
      }
    }
    title.value = manifest.title;
    renderList();
    status.textContent = "";
  };

  /** Share path of the note and the link map that resolves attachment names. */
  const noteLinks = (index: string) => {
    const links: Record<string, string> = {};
    for (const a of attachments) {
      links[a.path] = a.path;
      links[a.path.split("/").pop()!] = a.path;
      if (isNote(a.path)) links[a.path.replace(/\.md$/i, "")] = a.path;
    }
    return { [index]: links };
  };
  const indexPath = () =>
    manifest?.index ?? publishedIndex ?? `${title.value.trim().replace(/[\\/:*?"<>|#^[\]]/g, "-") || "Note"}.md`;

  $<HTMLButtonElement>("np-preview-button")!.addEventListener("click", async () => {
    const preview = $<HTMLElement>("np-preview")!;
    const render = await loadRender();
    const index = indexPath();
    const m: Manifest = {
      title: title.value,
      index,
      files: [
        { path: index, id: index, mime: "text/markdown", size: 0 },
        ...attachments.map((a) => ({ path: a.path, id: a.path, mime: mimeOf(a), size: 0 })),
      ],
      links: noteLinks(index),
    };
    preview.innerHTML = render.renderNote(JSON.stringify(m), "/preview", index, { [index]: text.value });
    for (const el of preview.querySelectorAll<HTMLElement>("[data-asset]")) {
      const a = attachments.find((x) => x.path === el.dataset.asset);
      if (!a) continue;
      let blob: Blob;
      if ("file" in a) blob = a.file;
      else {
        const bytes = await fetchBytes(`/s/${slug}/-/f/${encodeURIComponent(a.kept.entry.id)}`);
        blob = new Blob([keys ? await decrypt(keys, bytes) : bytes], { type: a.kept.entry.mime });
      }
      const url = URL.createObjectURL(blob);
      if (el instanceof HTMLAnchorElement) el.href = url;
      else el.setAttribute("src", url);
    }
    preview.hidden = false;
    await enhanceNote(preview);
  });

  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const button = $<HTMLButtonElement>("np-publish")!;
    button.disabled = true;
    try {
      const created = !shareId;
      if (!shareId) {
        const enc = toggle?.checked ?? false;
        const share = await call<{ id: number; slug: string }>("POST", "/api/shares", {
          kind: "note",
          encrypted: enc,
          history_mode: $<HTMLSelectElement>("np-history")?.value ?? "none",
          slug: $<HTMLInputElement>("np-slug")?.value.trim() || undefined,
        });
        shareId = share.id;
        slug = share.slug;
        secret = enc ? newSecret() : undefined;
      }
      const index = indexPath();
      const noteTitle = title.value.trim() || "Note";
      const files = [{ path: index, mime: "text/markdown", data: te.encode(text.value) }];
      const local = attachments.flatMap((a) => ("file" in a ? [a] : []));
      files.push(
        ...(await Promise.all(
          local.map(async (a) => ({ path: a.path, mime: mimeOf(a), data: new Uint8Array(await a.file.arrayBuffer()) })),
        )),
      );
      const kept = attachments.flatMap((a) => ("kept" in a ? [a.kept] : []));
      const og = secret
        ? undefined
        : new Uint8Array(
            await ogImage({
              eyebrow: d.site ?? "",
              title: noteTitle,
              description: excerpt(text.value),
              footer: location.host,
              font: await fetch("/assets/manrope.woff2").then((r) => r.arrayBuffer()).catch(() => undefined),
            }),
          );
      const res = await publishVersion(
        api,
        {
          shareId,
          secret,
          title: noteTitle,
          index,
          links: noteLinks(index),
          files,
          kept,
          message: $<HTMLInputElement>("np-message")!.value.trim() || undefined,
          og,
        },
        (t) => (status.textContent = t),
      );
      const link = `${location.origin}/s/${slug}${secret ? `#${secret}` : ""}`;
      status.textContent = "";
      publishedIndex = index;
      showResult(link, res.number, created && !!secret);
      if (created) history.replaceState(null, "", `/dashboard/shares/${shareId}/edit${secret ? `#${secret}` : ""}`);
    } catch (err) {
      status.textContent = `Publish failed: ${(err as Error).message}`;
    } finally {
      button.disabled = false;
    }
  });

  try {
    await load();
  } catch (err) {
    status.textContent = `Could not load the note: ${(err as Error).message}`;
  }
}

function showResult(link: string, version: number, newKey: boolean) {
  const result = $<HTMLElement>("np-result")!;
  result.innerHTML = `<aside class="cf-alert" data-tone="success"><div class="cf-stack">
<p></p>
<div class="cf-code-block" data-cf-copy-scope><div class="cf-code-block__toolbar"><span></span><button type="button" class="cf-code-copy" data-cf-copy-button><span data-cf-copy-label>Copy</span></button></div><pre class="cf-code-block__pre"><code data-cf-copy-source></code></pre></div>
<p><a class="cf-link" target="_blank" rel="noreferrer">Open</a></p>
</div></aside>`;
  result.querySelector("p")!.textContent =
    `Published version ${version}.` + (newKey ? " Save this link: the key is not stored on the server." : "");
  result.querySelector("code")!.textContent = link;
  result.querySelector("a")!.href = link;
}
