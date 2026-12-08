// Data shapes shared by the API, the shell and the pages.

export interface FileEntry {
  path: string;
  id: string;
  mime: string;
}

export interface Manifest {
  title: string;
  index: string;
  files: FileEntry[];
  links: Record<string, Record<string, string>>;
}

export interface ShareInfo {
  slug: string;
  kind: "note" | "folder";
  encrypted: boolean;
  history_mode: "none" | "list" | "diff";
  title: string | null;
}

export interface Version {
  id: number;
  number: number;
  message: string | null;
  created_at: number;
}

export interface TreeItem {
  name: string;
  href: string;
  depth: number;
  folder: boolean;
}

export interface NoteView {
  view: "note";
  share: ShareInfo;
  version: Version;
  pinned: boolean;
  base: string;
  /** Rendered note for plain shares; null for encrypted ones. */
  note: { id: string; path: string; title: string; html: string } | null;
  tree: TreeItem[];
}

export interface HistoryView {
  view: "history";
  share: ShareInfo;
  versions: Version[];
}

export interface DiffView {
  view: "diff";
  share: ShareInfo;
  a: number;
  b: number;
  files: { path: string; html: string }[] | null;
}

export type PageView = NoteView | HistoryView | DiffView;
