// Support for the Ink plugin (handwriting and drawings).
//
// Current Ink saves each writing or drawing as an SVG and embeds it as
// ` ![InkWriting](<Ink/Writing/x.svg>) [Edit Writing](…)`; the renderer drops the edit link.
// Legacy Ink (before 0.4) used ```handwritten-ink / ```handdrawn-ink code blocks pointing to
// `.writing` / `.drawing` JSON files with a `previewUri` image.
import { type App, TFile } from "obsidian";
import type { SourceFile } from "../../web/src/lib/publish";

const te = new TextEncoder();
const td = new TextDecoder();
const INK_METADATA = /<metadata>(?:(?!<\/metadata>)[\s\S])*<ink\b[\s\S]*?<\/metadata>/;
// Stroke colours on <path> elements (attributes and inline styles), except none/transparent.
const PAINT_ATTR = /\b(fill|stroke)="(?!none"|transparent")[^"]*"/gi;
const PAINT_STYLE = /\b(fill|stroke)\s*:\s*(?!none|transparent)[^;"]+/gi;
const INK = "#1e1e1e";

/**
 * Paint all strokes one dark colour. Ink bakes the colours of the theme it was drawn in
 * (light strokes in dark mode), so the page decides: dark on light, inverted in dark theme.
 */
function recolor(svg: string): string {
  return svg.replace(/<path\b[^>]*>/g, (tag) => tag.replace(PAINT_ATTR, `$1="${INK}"`).replace(PAINT_STYLE, `$1:${INK}`));
}
// A legacy block may be indented or quoted (inside a list item or a callout): the prefix is
// captured and must repeat on the closing fence.
const LEGACY_BLOCK = /^([ \t>]*)```(handwritten-ink|handdrawn-ink)[^\n]*\n([\s\S]*?)\n\1```[ \t]*$/gm;

/**
 * Clean an Ink SVG for the web: drop the stroke data in `<metadata>` (it can be megabytes)
 * and paint the strokes dark (see `recolor`). Returns null for other SVGs.
 */
export function cleanInkSvg(svg: string): string | null {
  if (!INK_METADATA.test(svg)) return null;
  return recolor(svg.replace(INK_METADATA, ""));
}

/** Rename Ink SVGs to `*.ink.svg` (styled as drawings) and clean them. Returns old → new paths. */
export function processInkSvgs(files: SourceFile[]): Map<string, string> {
  const renamed = new Map<string, string>();
  for (const f of files) {
    if (f.mime !== "image/svg+xml" || f.path.endsWith(".ink.svg")) continue;
    const clean = cleanInkSvg(td.decode(f.data));
    if (clean === null) continue;
    const path = f.path.replace(/\.svg$/i, ".ink.svg");
    renamed.set(f.path, path);
    f.path = path;
    f.data = te.encode(clean);
  }
  return renamed;
}

function previewBytes(preview: string): { data: Uint8Array<ArrayBuffer>; ext: string } | null {
  if (preview.trimStart().startsWith("<svg")) return { data: te.encode(recolor(preview)), ext: "ink.svg" };
  const m = /^data:image\/(svg\+xml|png)(;base64)?,(.*)$/s.exec(preview);
  if (!m) return null;
  const raw = m[2] ? Uint8Array.from(atob(m[3]), (c) => c.charCodeAt(0)) : te.encode(decodeURIComponent(m[3]));
  if (m[1] === "png") return { data: raw, ext: "png" };
  return { data: te.encode(recolor(td.decode(raw))), ext: "ink.svg" };
}

/**
 * Replace legacy Ink code blocks in a note with image embeds of their preview.
 * Adds the previews to `files` and the resolved links to `links`.
 */
/** Image of a legacy writing/drawing: the SVG made by Ink's migration, else its `previewUri`. */
async function legacyImage(app: App, filepath: string): Promise<ReturnType<typeof previewBytes>> {
  const migrated = app.vault.getAbstractFileByPath(filepath.replace(/\.(writing|drawing)$/i, ".svg"));
  if (migrated instanceof TFile) {
    const svg = await app.vault.read(migrated);
    return { data: te.encode(cleanInkSvg(svg) ?? recolor(svg)), ext: "ink.svg" };
  }
  const file = app.vault.getAbstractFileByPath(filepath);
  if (!(file instanceof TFile)) return null;
  return previewBytes(JSON.parse(await app.vault.read(file)).previewUri ?? "");
}

/**
 * Replace legacy Ink code blocks in a note with image embeds of their picture.
 * Adds the pictures to `files` and the resolved links to `links`.
 */
export async function convertLegacyInk(
  app: App,
  note: SourceFile,
  files: SourceFile[],
  links: Record<string, string>,
): Promise<void> {
  const text = td.decode(note.data);
  const blocks = [...text.matchAll(LEGACY_BLOCK)];
  if (!blocks.length) return;
  const replacements = new Map<string, string>();
  for (const [block, prefix, , body] of blocks) {
    let image: ReturnType<typeof previewBytes> = null;
    let settings: { filepath?: string; width?: number } = {};
    try {
      const json = body
        .split("\n")
        .map((l) => (l.startsWith(prefix) ? l.slice(prefix.length) : l))
        .join("\n");
      settings = JSON.parse(json);
      if (settings.filepath) image = await legacyImage(app, settings.filepath);
    } catch {
      // Broken block: leave it as it is.
    }
    if (!image || !settings.filepath) continue;
    const path = `_assets/${settings.filepath.replace(/\.(writing|drawing)$/i, "")}.${image.ext}`;
    if (!files.some((f) => f.path === path)) {
      files.push({ path, mime: image.ext === "png" ? "image/png" : "image/svg+xml", data: image.data });
    }
    links[path] = path;
    const width = Number.isFinite(settings.width) ? `|${Math.round(settings.width!)}` : "";
    replacements.set(block, `${prefix}![Ink${width}](<${path}>)`);
  }
  let out = text;
  for (const [block, embed] of replacements) out = out.replace(block, embed);
  note.data = te.encode(out);
}
