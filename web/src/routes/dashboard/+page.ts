import { load as apiLoad } from "$lib/api";

export interface Share {
  id: number;
  slug: string;
  kind: "note" | "folder";
  encrypted: number;
  history_mode: "none" | "list" | "diff";
  title: string | null;
  latest: number | null;
  updated_at: number;
}

export const load = async ({ url, fetch }) => ({ shares: await apiLoad<Share[]>("/api/shares", url, fetch) });
