// Collect the files of a share and resolve Obsidian links between them.
import { type App, TFile, TFolder, getLinkpath } from "obsidian";

export interface Collected {
  /** Share path → vault file. */
  files: Map<string, TFile>;
  /** Share path of the entry note. */
  index: string;
  /** md share path → (link target as written → resolved share path). */
  links: Record<string, Record<string, string>>;
}

const isNote = (f: TFile) => f.extension.toLowerCase() === "md";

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

  const byVault = new Map<string, TFile>();
  const queue: TFile[] = [];
  const add = (f: TFile) => {
    if (byVault.has(f.path) || ignored(f.path)) return;
    byVault.set(f.path, f);
    if (isNote(f)) queue.push(f);
  };

  let index: TFile;
  if (root instanceof TFolder) {
    const notes = app.vault.getMarkdownFiles().filter((f) => f.path.startsWith(prefix));
    notes.forEach(add);
    index =
      notes.find((f) => f.path === `${prefix}index.md` || f.path === `${prefix}README.md`) ??
      notes.find((f) => f.basename === root.name) ??
      notes.sort((a, b) => a.path.localeCompare(b.path))[0];
    if (!index) throw new Error("The folder has no notes");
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
      if (embed || !isNote(target)) add(target);
      pending.push([note, link, embed]);
    }
  }

  for (const [note, link] of pending) {
    const linkpath = getLinkpath(link);
    const target = app.metadataCache.getFirstLinkpathDest(linkpath, note.path);
    if (!target || !byVault.has(target.path)) continue;
    (links[sharePath(note)] ??= {})[linkpath] = sharePath(target);
  }

  const files = new Map<string, TFile>();
  for (const f of byVault.values()) files.set(sharePath(f), f);
  return { files, index: sharePath(index), links };
}
