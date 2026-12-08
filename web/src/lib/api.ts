// JSON API client for the web app (session cookie auth).
import { error, redirect } from "@sveltejs/kit";

export class ApiError extends Error {
  constructor(
    public status: number,
    message: string,
  ) {
    super(message);
  }
}

export async function api<T>(method: string, path: string, body?: unknown, f: typeof fetch = fetch): Promise<T> {
  const binary = body instanceof ArrayBuffer;
  const res = await f(path, {
    method,
    credentials: "same-origin",
    headers: body === undefined ? {} : { "content-type": binary ? "application/octet-stream" : "application/json" },
    body: binary ? body : body === undefined ? undefined : JSON.stringify(body),
  });
  if (!res.ok) {
    const data = await res.json().catch(() => ({}));
    throw new ApiError(res.status, data.error ?? `HTTP ${res.status}`);
  }
  return res.status === 204 ? (undefined as T) : res.json();
}

/** For page loads: send logged-out users to the login page and turn API errors into error pages. */
export async function load<T>(path: string, url: URL, f: typeof fetch): Promise<T> {
  try {
    return await api<T>("GET", path, undefined, f);
  } catch (e) {
    if (e instanceof ApiError && e.status === 401) {
      redirect(303, `/login?return_to=${encodeURIComponent(url.pathname + url.search)}`);
    }
    if (e instanceof ApiError) error(e.status, e.message);
    throw e;
  }
}

export const date = (ts: number) =>
  new Date(ts * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
