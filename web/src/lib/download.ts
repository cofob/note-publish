// Downloads of a share: the shown note as markdown or every file as a zip.
import { CONCURRENCY, isNote, pool } from "./publish";
import { decryptFile, fetchBytes, fileUrl, type EncryptedShare } from "./encrypted";
import type { FileEntry, Manifest } from "./types";

const td = new TextDecoder();

/** Files of the shown version: the manifest and a reader that returns plain bytes. */
export type ShareFiles = () => Promise<{ manifest: Manifest; read: (f: FileEntry) => Promise<Uint8Array<ArrayBuffer>> }>;

export const plainFiles =
  (base: string): ShareFiles =>
  async () => ({
    manifest: JSON.parse(td.decode(await fetchBytes(`${base}/-/manifest`))),
    read: (f) => fetchBytes(fileUrl(base, f.id)),
  });

export const encryptedFiles =
  (e: EncryptedShare): ShareFiles =>
  async () => ({ manifest: e.manifest, read: (f) => decryptFile(e, f.id) });

function save(blob: Blob, name: string) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = name;
  a.click();
  window.setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
}

const safeName = (name: string) => name.replace(/[\\/:*?"<>|]/g, "-").trim() || "note";

export async function downloadNote(load: ShareFiles, noteId: string) {
  const { manifest, read } = await load();
  const entry = manifest.files.find((f) => f.id === noteId);
  if (!entry) throw new Error("note not found");
  save(new Blob([await read(entry)], { type: "text/markdown" }), safeName(entry.path.split("/").pop()!));
}

export async function downloadZip(load: ShareFiles) {
  const { manifest, read } = await load();
  const { zipSync } = await import("fflate");
  const files = await pool(manifest.files, CONCURRENCY, async (f) => [f.path, await read(f)] as const);
  // Text compresses well; media is already compressed, so it is stored.
  const zip = zipSync(Object.fromEntries(files.map(([path, data]) => [path, [data, { level: isNote(path) ? 6 : 0 }]])));
  save(new Blob([zip], { type: "application/zip" }), `${safeName(manifest.title)}.zip`);
}
