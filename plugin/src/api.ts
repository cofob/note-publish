// HTTP client for the note-publish server API.
import { requestUrl, type RequestUrlParam } from "obsidian";

export type HistoryMode = "none" | "list" | "diff";

export interface Share {
  id: number;
  slug: string;
  kind: "note" | "folder";
  encrypted: number;
  history_mode: HistoryMode;
  latest: number | null;
  url: string;
}

export interface Version {
  number: number;
  message: string | null;
  created_at: number;
}

export interface VersionFile {
  path: string;
  sha256: string;
  size: number;
  mime: string;
  role: "md" | "asset" | "og" | "manifest";
}

export class Api {
  constructor(
    private server: string,
    private token: string,
  ) {}

  private async call<T>(method: string, path: string, body?: unknown): Promise<T> {
    const req: RequestUrlParam = {
      url: `${this.server}${path}`,
      method,
      headers: { Authorization: `Bearer ${this.token}` },
      throw: false,
    };
    if (body instanceof ArrayBuffer) {
      req.body = body;
      req.contentType = "application/octet-stream";
    } else if (body !== undefined) {
      req.body = JSON.stringify(body);
      req.contentType = "application/json";
    }
    const res = await requestUrl(req);
    if (res.status >= 400) {
      let message = `HTTP ${res.status}`;
      try {
        message = res.json.error ?? message;
      } catch {
        // Not JSON.
      }
      throw new Error(message);
    }
    return res.status === 204 ? (undefined as T) : res.json;
  }

  me() {
    return this.call<{ name: string }>("GET", "/api/me");
  }

  createShare(kind: Share["kind"], encrypted: boolean, history_mode: HistoryMode, slug?: string) {
    return this.call<Share>("POST", "/api/shares", { kind, encrypted, history_mode, slug });
  }

  getShare(id: number) {
    return this.call<Share>("GET", `/api/shares/${id}`);
  }

  updateShare(id: number, patch: { slug?: string; history_mode?: HistoryMode }) {
    return this.call<Share>("PATCH", `/api/shares/${id}`, patch);
  }

  deleteShare(id: number) {
    return this.call<void>("DELETE", `/api/shares/${id}`);
  }

  versions(id: number) {
    return this.call<Version[]>("GET", `/api/shares/${id}/versions`);
  }

  deleteVersion(id: number, n: number) {
    return this.call<void>("DELETE", `/api/shares/${id}/versions/${n}`);
  }

  prepare(id: number, files: VersionFile[]) {
    return this.call<{ missing: string[] }>("POST", `/api/shares/${id}/versions/prepare`, { files });
  }

  upload(sha256: string, data: ArrayBuffer) {
    return this.call<void>("PUT", `/api/blobs/${sha256}`, data);
  }

  commit(id: number, files: VersionFile[], message?: string, title?: string) {
    return this.call<{ number: number; url: string }>("POST", `/api/shares/${id}/versions`, {
      files,
      message,
      title,
    });
  }
}
