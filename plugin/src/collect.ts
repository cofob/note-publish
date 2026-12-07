// Collect the files of a share and resolve Obsidian links between them.
import { type App, TFile, TFolder, getLinkpath } from "obsidian";

export interface Collected {
  /** Share path → vault file. */
  files: Map<string, TFile>;
  /** Share path of the rendered SVG → Excalidraw drawing. */
  drawings: Map<string, TFile>;
  /** Generated entry note when the share root is a drawing or a folder with drawings only. */
  generated?: { path: string; text: string };
  /** Share path of the entry note. */
  index: string;
  /** md share path → (link target as written → resolved share path). */
  links: Record<string, Record<string, string>>;
}

const isNote = (f: TFile) => f.extension.toLowerCase() === "md";

/** Excalidraw drawing: `*.excalidraw.md`, legacy `*.excalidraw`, or the plugin's frontmatter key. */
export function isDrawing(app: App, f: TFile): boolean {
  if (f.extension.toLowerCase() === "excalidraw" || /\.excalidraw\.md$/i.test(f.path)) return true;
  return isNote(f) && app.metadataCache.getFileCache(f)?.frontmatter?.["excalidraw-plugin"] !== undefined;
}

function globToRegExp(glob: string): RegExp {
  const re = glob
    .trim()
    .replace(/[.+^${}()|[\]\\]/g, "\\$&")
    .replace(/\*\*/g, "\u0000")
    .replace(/\*/g, "[^/]*")
    .replace(/\u0000/g, ".*");
  return new RegExp(`^${re}$`);
}

export function ignoreMatcher(patterns: string): (path: string) => boolean {
  const res = patterns
    .split("\n")
    .filter((p) => p.trim())
    .map(globToRegExp);
  return (path) => res.some((r) => r.test(path));
}

/**
 * Notes of the share: one note (plus notes it transcludes) or all notes of a folder.
 * Attachments referenced by any of them are added too.
 */
export function collect(app: App, root: TFile | TFolder, ignored: (path: string) => boolean): Collected {
  const dir = root instanceof TFolder ? root.path : (root.parent?.path ?? "");
  const prefix = dir === "/" || dir === "" ? "" : `${dir}/`;
  const sharePath = (f: TFile) => (f.path.startsWith(prefix) ? f.path.slice(prefix.length) : `_assets/${f.path}`);
  // Drawings are published as SVG next to where the drawing is: `Drawing.excalidraw.svg`.
  const drawingPath = (f: TFile) => `${sharePath(f).replace(/\.md$/i, "")}.svg`;

  const byVault = new Map<string, TFile>();
  const drawings = new Map<string, TFile>();
  const queue: TFile[] = [];
  const add = (f: TFile) => {
    if (ignored(f.path)) return;
    if (isDrawing(app, f)) {
      drawings.set(drawingPath(f), f);
      return;
    }
    if (byVault.has(f.path)) return;
    byVault.set(f.path, f);
    if (isNote(f)) queue.push(f);
  };
  const resolved = (f: TFile) => (isDrawing(app, f) ? drawingPath(f) : sharePath(f));

  let index: TFile | undefined;
  if (root instanceof TFolder) {
    const inFolder = app.vault.getFiles().filter((f) => f.path.startsWith(prefix));
    inFolder.filter((f) => isNote(f) || isDrawing(app, f)).forEach(add);
    const notes = inFolder.filter((f) => byVault.has(f.path) && isNote(f));
    index =
      notes.find((f) => f.path === `${prefix}index.md` || f.path === `${prefix}README.md`) ??
      notes.find((f) => f.basename === root.name) ??
      notes.sort((a, b) => a.path.localeCompare(b.path))[0];
    if (!index && !drawings.size) throw new Error("The folder has no notes or drawings");
  } else if (isDrawing(app, root)) {
    add(root);
  } else {
    index = root;
    add(root);
  }

  const links: Record<string, Record<string, string>> = {};
  const pending: [TFile, string, boolean][] = [];
  while (queue.length) {
    const note = queue.shift()!;
    const cache = app.metadataCache.getFileCache(note);
    const refs = [
      ...(cache?.embeds ?? []).map((r) => [r.link, true] as const),
      ...(cache?.links ?? []).map((r) => [r.link, false] as const),
    ];
    for (const [link, embed] of refs) {
      const target = app.metadataCache.getFirstLinkpathDest(getLinkpath(link), note.path);
      if (!target) continue;
      // Embedded notes and all attachments are part of the share; linked notes only in folders.
      if (embed || !isNote(target) || isDrawing(app, target)) add(target);
      pending.push([note, link, embed]);
    }
  }

  for (const [note, link] of pending) {
    const linkpath = getLinkpath(link);
    const target = app.metadataCache.getFirstLinkpathDest(linkpath, note.path);
    if (!target || !(byVault.has(target.path) || drawings.has(resolved(target)))) continue;
    (links[sharePath(note)] ??= {})[linkpath] = resolved(target);
  }

  const files = new Map<string, TFile>();
  for (const f of byVault.values()) files.set(sharePath(f), f);
  if (index) return { files, drawings, index: sharePath(index), links };

  // No notes: show the drawings on a generated page.
  const name = root.name.replace(/\.excalidraw(\.md)?$/i, "").replace(/\.md$/i, "");
  const path = `${name}.md`;
  const svgs = [...drawings.keys()].sort();
  links[path] = Object.fromEntries(svgs.map((p) => [p, p]));
  return { files, drawings, index: path, links, generated: { path, text: svgs.map((p) => `![[${p}]]`).join("\n\n") } };
}
