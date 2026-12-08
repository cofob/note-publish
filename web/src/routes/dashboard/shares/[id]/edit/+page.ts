import { load as apiLoad } from "$lib/api";
import type { EditShare } from "$lib/components/Editor.svelte";

export const load = async ({ url, params, fetch }) => ({
  share: await apiLoad<EditShare>(`/api/shares/${params.id}`, url, fetch),
});
