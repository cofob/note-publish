// Publish a note or folder from the vault as a new version of its share.
import type { App, TFile, TFolder } from "obsidian";
import { newSecret } from "../../web/src/crypto";
import { ogImage } from "../../web/src/og";
import { CONCURRENCY, pool, publishVersion, type SourceFile } from "../../web/src/publish";
import type { Api, HistoryMode } from "./api";
import { collect, ignoreMatcher } from "./collect";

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

  let read = 0;
  const files: SourceFile[] = await pool([...collected.files], CONCURRENCY, async ([path, file]) => {
    const data = new Uint8Array(await app.vault.readBinary(file));
    onProgress(`Read ${++read}/${collected.files.size}`);
    return { path, mime: mimeOf(file), data };
  });
  const title = "extension" in root ? root.basename : root.name;
  const subtitle = kind === "folder" ? `${files.length} files` : (root.parent?.path ?? "");
  const og = state.secret
    ? undefined
    : new Uint8Array(await ogImage(title, subtitle === "/" ? "" : subtitle, opts.siteName));

  const res = await publishVersion(
    api,
    {
      shareId: state.id,
      secret: state.secret,
      title,
      index: collected.index,
      links: collected.links,
      files,
      message: opts.message,
      og,
    },
    onProgress,
  );
  return { ...state, lastVersion: res.number };
}
