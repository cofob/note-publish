// Build a version (manifest, files, og image), upload missing blobs and commit it.
import type { App, TFile, TFolder } from "obsidian";
import { deriveKeys, encrypt, newSecret, sha256Hex, type ShareKeys } from "../../web/src/crypto";
import { Api, type HistoryMode, type VersionFile } from "./api";
import { collect, ignoreMatcher } from "./collect";
import { ogImage } from "./og";

export interface ShareState {
  id: number;
  slug: string;
  kind: "note" | "folder";
  /** Encryption secret (URL fragment) for encrypted shares. */
  secret?: string;
  lastVersion: number;
}

export interface PublishOptions {
  encrypted: boolean;
  historyMode: HistoryMode;
  ignore: string;
  message?: string;
  siteName: string;
}

const MIME: Record<string, string> = {
  md: "text/markdown",
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  avif: "image/avif",
  svg: "image/svg+xml",
  bmp: "image/bmp",
  mp4: "video/mp4",
  webm: "video/webm",
  mov: "video/quicktime",
  mkv: "video/x-matroska",
  ogv: "video/ogg",
  mp3: "audio/mpeg",
  wav: "audio/wav",
  ogg: "audio/ogg",
  m4a: "audio/mp4",
  flac: "audio/flac",
  pdf: "application/pdf",
  txt: "text/plain",
};

const mimeOf = (f: TFile) => MIME[f.extension.toLowerCase()] ?? "application/octet-stream";
const te = new TextEncoder();

interface Upload {
  file: VersionFile;
  data: Uint8Array<ArrayBuffer>;
}

async function prepareFile(
  keys: ShareKeys | null,
  path: string,
  role: VersionFile["role"],
  mime: string,
  plain: Uint8Array<ArrayBuffer>,
): Promise<Upload> {
  const data = keys ? await encrypt(keys, plain) : plain;
  return { file: { path, sha256: await sha256Hex(data), size: data.byteLength, mime, role }, data };
}

/** Stable opaque id of a path in an encrypted share. */
async function opaqueId(secret: string, path: string) {
  return (await sha256Hex(te.encode(`${secret}\n${path}`))).slice(0, 24);
}

export function shareUrl(server: string, state: ShareState) {
  return `${server}/s/${state.slug}${state.secret ? `#${state.secret}` : ""}`;
}

export async function publish(
  app: App,
  api: Api,
  root: TFile | TFolder,
  existing: ShareState | undefined,
  opts: PublishOptions,
  onProgress: (text: string) => void,
): Promise<ShareState> {
  const kind = "extension" in root ? "note" : "folder";
  const collected = collect(app, root, ignoreMatcher(opts.ignore));
  let state = existing;
  if (!state) {
    const share = await api.createShare(kind, opts.encrypted, opts.historyMode);
    state = { id: share.id, slug: share.slug, kind, secret: opts.encrypted ? newSecret() : undefined, lastVersion: 0 };
  }
  const keys = state.secret ? await deriveKeys(state.secret) : null;

  const uploads: Upload[] = [];
  const entries = [];
  let i = 0;
  for (const [path, file] of collected.files) {
    onProgress(`Reading ${++i}/${collected.files.size}: ${file.name}`);
    const id = state.secret ? await opaqueId(state.secret, path) : path;
    const plain = new Uint8Array(await app.vault.readBinary(file));
    const up = await prepareFile(keys, id, file.extension.toLowerCase() === "md" ? "md" : "asset", mimeOf(file), plain);
    uploads.push(up);
    entries.push({ path, id, mime: mimeOf(file), size: file.stat.size });
  }

  const title = "extension" in root ? root.basename : root.name;
  const manifest = { title, index: collected.index, files: entries, links: collected.links };
  uploads.push(
    await prepareFile(keys, ".np/manifest.json", "manifest", "application/json", te.encode(JSON.stringify(manifest))),
  );
  if (!keys) {
    const subtitle = kind === "folder" ? `${collected.files.size} files` : (root.parent?.path ?? "");
    const png = new Uint8Array(await ogImage(title, subtitle === "/" ? "" : subtitle, opts.siteName));
    uploads.push(await prepareFile(null, ".np/og.png", "og", "image/png", png));
  }

  const files = uploads.map((u) => u.file);
  const { missing } = await api.prepare(state.id, files);
  const need = new Set(missing);
  const toSend = uploads.filter((u) => need.delete(u.file.sha256));
  for (const [n, u] of toSend.entries()) {
    onProgress(`Uploading ${n + 1}/${toSend.length}`);
    await api.upload(u.file.sha256, u.data.buffer);
  }
  const res = await api.commit(state.id, files, opts.message, keys ? undefined : title);
  return { ...state, lastVersion: res.number };
}
