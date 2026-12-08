// Data the server embeds in the shell (`#np-data`): site settings, the user and the first page.
import type { PageView } from "./types";

export interface Boot {
  site: string;
  ogBrand: string;
  user: { name: string } | null;
  /** First page: a viewer page, an error, or null for pages that load their own data. */
  page: PageView | { error: { status: number; message: string } } | null;
}

function read(): Boot {
  const el = typeof document === "undefined" ? null : document.getElementById("np-data");
  try {
    return el ? JSON.parse(el.textContent ?? "") : { site: "cofob share", ogBrand: "cfb shr", user: null, page: null };
  } catch {
    return { site: "cofob share", ogBrand: "cfb shr", user: null, page: null };
  }
}

export const boot = read();

const firstPath = typeof location === "undefined" ? "" : location.pathname;
let used = false;

/** The embedded page data, once, and only for the URL the shell was served for. */
export function takeInitial(url: URL): Boot["page"] {
  if (used || url.pathname !== firstPath) return null;
  used = true;
  return boot.page;
}
