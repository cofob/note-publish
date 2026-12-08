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

/** Parallel requests for uploads and file reads. */
export const CONCURRENCY = 6;

/** Map `items` with at most `limit` calls of `fn` running at once; results keep their order. */
export async function pool<T, R>(items: T[], limit: number, fn: (item: T, index: number) => Promise<R>): Promise<R[]> {
  const results: R[] = new Array(items.length);
  let next = 0;
  const worker = async () => {
    while (next < items.length) {
      const i = next++;
      results[i] = await fn(items[i], i);
    }
  };
  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, worker));
  return results;
}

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
  let prepared = 0;
  const fresh = await pool(v.files, CONCURRENCY, async (f) => {
    const id = v.secret ? await opaqueId(v.secret, f.path) : f.path;
    const upload = await prepare(keys, id, isNote(f.path) ? "md" : "asset", f.mime, f.data);
    onProgress(`Prepared ${++prepared}/${v.files.length}`);
    return { upload, entry: { path: f.path, id, mime: f.mime, size: f.data.byteLength } };
  });
  const uploads = fresh.map((f) => f.upload);
  const entries = [...(v.kept ?? []).map((k) => k.entry), ...fresh.map((f) => f.entry)];
  const manifest: Manifest = { title: v.title, index: v.index, files: entries, links: v.links };
  const json = te.encode(JSON.stringify(manifest));
  uploads.push(await prepare(keys, ".np/manifest.json", "manifest", "application/json", json));
  if (!keys && v.og) uploads.push(await prepare(null, ".np/og.png", "og", "image/png", v.og));

  const files = [...(v.kept ?? []).map((k) => k.file), ...uploads.map((u) => u.file)];
  const { missing } = await t.prepare(v.shareId, files);
  const need = new Set(missing);
  const toSend = uploads.filter((u) => need.delete(u.file.sha256));
  let sent = 0;
  await pool(toSend, CONCURRENCY, async (u) => {
    await t.upload(u.file.sha256, u.data.buffer);
    onProgress(`Uploaded ${++sent}/${toSend.length}`);
  });
  return t.commit(v.shareId, files, v.message, keys ? undefined : v.title);
}
