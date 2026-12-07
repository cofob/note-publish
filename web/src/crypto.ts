// End-to-end encryption shared by the Obsidian plugin and the viewer.
//
// The share secret is 32 random bytes, base64url-encoded in the URL fragment.
// Two keys are derived from it with HMAC-SHA256:
//   enc   = HMAC(secret, "note-publish/enc")    -> AES-256-GCM key
//   nonce = HMAC(secret, "note-publish/nonce")  -> HMAC key for deterministic nonces
// Each blob is `nonce (12 bytes) || AES-GCM ciphertext+tag`, where
// nonce = HMAC(nonceKey, plaintext)[0..12]. Equal files give equal blobs, so
// unchanged attachments are not uploaded again for a new version.

const te = new TextEncoder();

export function toBase64Url(bytes: Uint8Array): string {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function fromBase64Url(s: string): Uint8Array<ArrayBuffer> {
  const b = atob(s.replace(/-/g, "+").replace(/_/g, "/"));
  const out = new Uint8Array(b.length);
  for (let i = 0; i < b.length; i++) out[i] = b.charCodeAt(i);
  return out;
}

export function newSecret(): string {
  return toBase64Url(crypto.getRandomValues(new Uint8Array(32)));
}

export interface ShareKeys {
  enc: CryptoKey;
  nonce: CryptoKey;
}

async function hmac(key: Uint8Array<ArrayBuffer>, data: Uint8Array<ArrayBuffer>): Promise<Uint8Array<ArrayBuffer>> {
  const k = await crypto.subtle.importKey("raw", key, { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return new Uint8Array(await crypto.subtle.sign("HMAC", k, data));
}

export async function deriveKeys(secret: string): Promise<ShareKeys> {
  const raw = fromBase64Url(secret);
  if (raw.length !== 32) throw new Error("invalid key");
  const encRaw = await hmac(raw, te.encode("note-publish/enc"));
  const nonceRaw = await hmac(raw, te.encode("note-publish/nonce"));
  return {
    enc: await crypto.subtle.importKey("raw", encRaw, "AES-GCM", false, ["encrypt", "decrypt"]),
    nonce: await crypto.subtle.importKey("raw", nonceRaw, { name: "HMAC", hash: "SHA-256" }, false, ["sign"]),
  };
}

export async function encrypt(keys: ShareKeys, plain: Uint8Array<ArrayBuffer>): Promise<Uint8Array<ArrayBuffer>> {
  const iv = new Uint8Array(await crypto.subtle.sign("HMAC", keys.nonce, plain)).slice(0, 12);
  const ct = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv }, keys.enc, plain));
  const out = new Uint8Array(iv.length + ct.length);
  out.set(iv);
  out.set(ct, iv.length);
  return out;
}

export async function decrypt(keys: ShareKeys, blob: Uint8Array<ArrayBuffer>): Promise<Uint8Array<ArrayBuffer>> {
  const iv = blob.slice(0, 12);
  return new Uint8Array(await crypto.subtle.decrypt({ name: "AES-GCM", iv }, keys.enc, blob.slice(12)));
}

export async function sha256Hex(data: Uint8Array<ArrayBuffer>): Promise<string> {
  const h = new Uint8Array(await crypto.subtle.digest("SHA-256", data));
  return Array.from(h, (b) => b.toString(16).padStart(2, "0")).join("");
}
