import { error } from "@sveltejs/kit";
import { load as apiLoad } from "$lib/api";
import { takeInitial } from "$lib/boot";
import { openEncrypted } from "$lib/encrypted";
import type { NoteView, PageView } from "$lib/types";

/** Last encrypted note view: other notes of the same share version need no server round trip. */
let lastEncrypted: NoteView | undefined;

function sameEncryptedShare(pathname: string): NoteView | undefined {
  if (!lastEncrypted || !pathname.startsWith(lastEncrypted.base)) return;
  const rest = pathname.slice(lastEncrypted.base.length);
  return rest === "" || (rest.startsWith("/") && !rest.startsWith("/-/")) ? lastEncrypted : undefined;
}

export async function load({ url, params, fetch }) {
  const initial = takeInitial(url);
  if (initial && "error" in initial) error(initial.error.status, initial.error.message);
  const view =
    (initial as PageView | null) ??
    sameEncryptedShare(url.pathname) ??
    (await apiLoad<PageView>(`/api/view/${params.slug}${params.rest ? `/${params.rest}` : ""}`, url, fetch));
  // Start decrypting before the page renders: key, WASM and manifest load in parallel.
  const secret = url.hash.slice(1);
  const encrypted = view.view === "note" && view.share.encrypted;
  if (encrypted) lastEncrypted = view;
  const share = encrypted && secret ? openEncrypted(view.base, secret) : undefined;
  share?.catch(() => {});
  return { view, share };
}
