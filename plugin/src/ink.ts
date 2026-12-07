// Support for the Ink plugin (handwriting and drawings).
//
// Current Ink saves each writing or drawing as an SVG and embeds it as
// ` ![InkWriting](<Ink/Writing/x.svg>) [Edit Writing](…)`; the renderer drops the edit link.
// Legacy Ink (before 0.4) used ```handwritten-ink / ```handdrawn-ink code blocks pointing to
// `.writing` / `.drawing` JSON files with a `previewUri` image.
import { type App, TFile } from "obsidian";
import type { SourceFile } from "../../web/src/publish";

const te = new TextEncoder();
const td = new TextDecoder();
const INK_METADATA = /<metadata>(?:(?!<\/metadata>)[\s\S])*<ink\b[\s\S]*?<\/metadata>/;
const NEUTRAL = /\b(fill|stroke)="(#f2f2f2|#fff|#ffffff|white|#000|#000000|black)"/gi;
const LEGACY_BLOCK = /```(handwritten-ink|handdrawn-ink)\n([\s\S]*?)\n```/g;

/**
 * Clean an Ink SVG for the web: drop the stroke data in `<metadata>` (it can be megabytes)
 * and make neutral strokes dark so they show on a light page. Returns null for other SVGs.
 */
export function cleanInkSvg(svg: string): string | null {
  if (!INK_METADATA.test(svg)) return null;
  return svg
    .replace(INK_METADATA, "")
    .replace(/<path\b[^>]*>/g, (tag) => tag.replace(NEUTRAL, '$1="#1e1e1e"'));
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
  if (preview.trimStart().startsWith("<svg")) return { data: te.encode(preview), ext: "ink.svg" };
  const m = /^data:image\/(svg\+xml|png)(;base64)?,(.*)$/s.exec(preview);
  if (!m) return null;
  const raw = m[2] ? Uint8Array.from(atob(m[3]), (c) => c.charCodeAt(0)) : te.encode(decodeURIComponent(m[3]));
  return { data: raw, ext: m[1] === "png" ? "png" : "ink.svg" };
}

/**
 * Replace legacy Ink code blocks in a note with image embeds of their preview.
 * Adds the previews to `files` and the resolved links to `links`.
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
  for (const [block, , body] of blocks) {
    let preview: ReturnType<typeof previewBytes> = null;
    let filepath = "";
    try {
      filepath = JSON.parse(body).filepath;
      const file = app.vault.getAbstractFileByPath(filepath);
      if (file instanceof TFile) preview = previewBytes(JSON.parse(await app.vault.read(file)).previewUri ?? "");
    } catch {
      // Broken block: leave it as it is.
    }
    if (!preview) continue;
    const path = `_assets/${filepath.replace(/\.(writing|drawing)$/i, "")}.${preview.ext}`;
    if (!files.some((f) => f.path === path)) {
      files.push({ path, mime: preview.ext === "png" ? "image/png" : "image/svg+xml", data: preview.data });
    }
    links[path] = path;
    replacements.set(block, `![Ink](<${path}>)`);
  }
  let out = text;
  for (const [block, embed] of replacements) out = out.replace(block, embed);
  note.data = te.encode(out);
}
