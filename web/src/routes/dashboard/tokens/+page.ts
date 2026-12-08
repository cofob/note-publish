import { load as apiLoad } from "$lib/api";

export interface Token {
  id: number;
  name: string;
  created_at: number;
  last_used_at: number | null;
}

export const load = async ({ url, fetch }) => ({ tokens: await apiLoad<Token[]>("/api/tokens", url, fetch) });
