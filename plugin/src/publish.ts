// Publish a note or folder from the vault as a new version of its share.
import { type App, Notice, requestUrl, TFile, type TFolder } from "obsidian";
import { newSecret } from "../../web/src/lib/crypto";
import { excerpt, ogImage } from "../../web/src/lib/og";
import { CONCURRENCY, pool, publishVersion, type SourceFile } from "../../web/src/lib/publish";
import type { Api, HistoryMode } from "./api";
import { collect, ignoreMatcher } from "./collect";
import { convertLegacyInk, processInkSvgs } from "./ink";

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
  ogBrand: string;
  /** Server URL; also used to load the card font. */
  server: string;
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

/** The part of the Excalidraw plugin API (ExcalidrawAutomate) used here. */
interface ExcalidrawAutomate {
  getAPI(): ExcalidrawAutomate;
  getExportSettings(withBackground: boolean, withTheme: boolean): unknown;
  createSVG(path: string, embedFont: boolean, settings: unknown, loader?: unknown, theme?: string, padding?: number): Promise<SVGSVGElement>;
  destroy?(): void;
}

/**
 * Render a drawing to a self-contained SVG (fonts and embedded images included) with the
 * Excalidraw plugin. Without the plugin, use the SVG that its auto-export put next to the drawing.
 */
async function drawingSvg(app: App, drawing: TFile): Promise<Uint8Array<ArrayBuffer> | null> {
  const plugins = (app as unknown as { plugins?: { getPlugin(id: string): { ea?: ExcalidrawAutomate } | null } }).plugins;
  const ea = plugins?.getPlugin("obsidian-excalidraw-plugin")?.ea?.getAPI();
  if (ea) {
    try {
      const svg = await ea.createSVG(drawing.path, true, ea.getExportSettings(true, true), undefined, "light", 10);
      return new TextEncoder().encode(new XMLSerializer().serializeToString(svg));
    } finally {
      ea.destroy?.();
    }
  }
  const dir = drawing.parent?.path === "/" ? "" : `${drawing.parent?.path}/`;
  const base = drawing.basename.replace(/\.excalidraw$/i, "");
  for (const name of [`${drawing.basename}.svg`, `${base}.svg`]) {
    const exported = app.vault.getAbstractFileByPath(dir + name);
    if (exported instanceof TFile) return new Uint8Array(await app.vault.readBinary(exported));
  }
  return null;
}

/** Preview card: site and folder, title, beginning of the entry note, server host. */
async function card(root: TFile | TFolder, title: string, files: SourceFile[], index: string, opts: PublishOptions) {
  const notes = files.filter((f) => f.mime === "text/markdown").length;
  const where = "extension" in root ? root.parent?.path : `${notes} notes`;
  const text = new TextDecoder().decode(files.find((f) => f.path === index)?.data);
  const font = await requestUrl(`${opts.server}/assets/manrope.woff2`)
    .then((r) => r.arrayBuffer)
    .catch(() => undefined);
  return ogImage({
    site: opts.ogBrand,
    badge: where && where !== "/" ? where : undefined,
    title,
    description: excerpt(text),
    host: new URL(opts.server).host,
    font,
  });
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

  let read = 0;
  const files: SourceFile[] = await pool([...collected.files], CONCURRENCY, async ([path, file]) => {
    const data = new Uint8Array(await app.vault.readBinary(file));
    onProgress(`Read ${++read}/${collected.files.size}`);
    return { path, mime: mimeOf(file), data };
  });
  // Ink: clean SVGs (renamed to *.ink.svg) and convert legacy code block embeds.
  const renamed = processInkSvgs(files);
  for (const noteLinks of Object.values(collected.links)) {
    for (const [target, path] of Object.entries(noteLinks)) noteLinks[target] = renamed.get(path) ?? path;
  }
  for (const note of files.filter((f) => f.mime === "text/markdown")) {
    await convertLegacyInk(app, note, files, (collected.links[note.path] ??= {}));
  }
  // Excalidraw renders one drawing at a time.
  for (const [path, drawing] of collected.drawings) {
    onProgress(`Rendering drawing ${drawing.basename}`);
    const data = await drawingSvg(app, drawing);
    if (data) files.push({ path, mime: "image/svg+xml", data });
    else new Notice(`Skipped ${drawing.path}: enable the Excalidraw plugin or its SVG auto-export`);
  }
  if (collected.generated) {
    const { path, text } = collected.generated;
    files.push({ path, mime: "text/markdown", data: new TextEncoder().encode(text) });
  }
  const title = ("extension" in root ? root.basename : root.name).replace(/\.excalidraw$/i, "");
  const og = state.secret ? undefined : new Uint8Array(await card(root, title, files, collected.index, opts));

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
