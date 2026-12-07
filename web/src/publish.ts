// Build and upload one version of a share. Shared by the Obsidian plugin and the web editor.
import { deriveKeys, encrypt, sha256Hex, type ShareKeys } from "./crypto";

export type Role = "md" | "asset" | "og" | "manifest";

export interface VersionFile {
  path: string;
  sha256: string;
  size: number;
  mime: string;
  role: Role;
}

export interface ManifestEntry {
  /** Real path inside the share. */
  path: string;
  /** Storage path on the server (opaque for encrypted shares). */
  id: string;
  mime: string;
  size: number;
}

export interface Manifest {
  title: string;
  index: string;
  files: ManifestEntry[];
  links: Record<string, Record<string, string>>;
}

export interface Transport {
  prepare(shareId: number, files: VersionFile[]): Promise<{ missing: string[] }>;
  upload(sha256: string, data: ArrayBuffer): Promise<void>;
  commit(
    shareId: number,
    files: VersionFile[],
    message?: string,
    title?: string,
  ): Promise<{ number: number; url: string }>;
}

export interface SourceFile {
  path: string;
  mime: string;
  data: Uint8Array<ArrayBuffer>;
}

/** A file of the previous version that is reused without upload. */
export interface KeptFile {
  entry: ManifestEntry;
  file: VersionFile;
}

export interface VersionInput {
  shareId: number;
  /** Encryption secret; unset for plain shares. */
  secret?: string;
  title: string;
  index: string;
  links: Manifest["links"];
  files: SourceFile[];
  kept?: KeptFile[];
  message?: string;
  /** PNG preview card, used for plain shares only. */
  og?: Uint8Array<ArrayBuffer>;
}

const te = new TextEncoder();

export const isNote = (path: string) => /\.md$/i.test(path);

/** Stable opaque id of a path in an encrypted share. */
export async function opaqueId(secret: string, path: string) {
  return (await sha256Hex(te.encode(`${secret}\n${path}`))).slice(0, 24);
}

interface Upload {
  file: VersionFile;
  data: Uint8Array<ArrayBuffer>;
}

async function prepare(
  keys: ShareKeys | null,
  path: string,
  role: Role,
  mime: string,
  plain: Uint8Array<ArrayBuffer>,
): Promise<Upload> {
  const data = keys ? await encrypt(keys, plain) : plain;
  return { file: { path, sha256: await sha256Hex(data), size: data.byteLength, mime, role }, data };
}

export async function publishVersion(t: Transport, v: VersionInput, onProgress: (text: string) => void = () => {}) {
  const keys = v.secret ? await deriveKeys(v.secret) : null;
  const uploads: Upload[] = [];
  const entries = (v.kept ?? []).map((k) => k.entry);
  for (const [i, f] of v.files.entries()) {
    onProgress(`Preparing ${i + 1}/${v.files.length}: ${f.path}`);
    const id = v.secret ? await opaqueId(v.secret, f.path) : f.path;
    uploads.push(await prepare(keys, id, isNote(f.path) ? "md" : "asset", f.mime, f.data));
    entries.push({ path: f.path, id, mime: f.mime, size: f.data.byteLength });
  }
  const manifest: Manifest = { title: v.title, index: v.index, files: entries, links: v.links };
  const json = te.encode(JSON.stringify(manifest));
  uploads.push(await prepare(keys, ".np/manifest.json", "manifest", "application/json", json));
  if (!keys && v.og) uploads.push(await prepare(null, ".np/og.png", "og", "image/png", v.og));

  const files = [...(v.kept ?? []).map((k) => k.file), ...uploads.map((u) => u.file)];
  const { missing } = await t.prepare(v.shareId, files);
  const need = new Set(missing);
  const toSend = uploads.filter((u) => need.delete(u.file.sha256));
  for (const [i, u] of toSend.entries()) {
    onProgress(`Uploading ${i + 1}/${toSend.length}`);
    await t.upload(u.file.sha256, u.data.buffer);
  }
  return t.commit(v.shareId, files, v.message, keys ? undefined : v.title);
}
