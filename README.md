# note-publish

Share Obsidian notes and folders with attachments by link, like a gist:
`https://note.cofob.dev/s/{slug}#{key}`.

- Obsidian-flavoured markdown: wikilinks, embeds, callouts, highlights, tags, math, mermaid, footnotes.
- Images, video, audio and any files.
- Versions, with a per-share history view for readers: hidden, list, or list with diffs.
- Optional end-to-end encryption. The key is only in the URL fragment; the server stores ciphertext.
- `og:image` preview cards for unencrypted shares.
- Publishing needs an OIDC login with a role (Keycloak at auth.cofob.dev).

## Layout

| Path             | What                                                                      |
| ---------------- | ------------------------------------------------------------------------- |
| `crates/render`  | Markdown → HTML. Used by the server, the Worker and the browser (WASM).   |
| `crates/core`    | Routes, templates, OIDC, `Sql` / `BlobStore` / `Http` traits.              |
| `crates/server`  | Native binary: SQLite + S3-compatible storage or local filesystem.        |
| `crates/worker`  | Cloudflare Worker: D1 + R2.                                               |
| `migrations`     | SQL migrations shared by both backends.                                   |
| `web`            | SvelteKit frontend (SPA) on the design system: viewer, editor, dashboard.  |
| `plugin`         | Obsidian plugin.                                                          |

## Development

```bash
nix develop
(cd web && bun install && bun run build)   # build the frontend before the Rust crates
cargo clippy --workspace --all-targets
cargo test
(cd web && bun run check)
```

The Rust server serves the SvelteKit build (`web/build`) as a single-page app. It fills the
`200.html` shell with og tags and the data of the first page; later pages use the JSON API.
For frontend development run the server on port 8099 and `bun run dev` in `web/`.

## Keycloak

Create a confidential OpenID Connect client `note-publish` with standard flow and PKCE (S256).
Redirect URI: `https://<host>/auth/callback`. Create the client role `publisher` and assign it to
users who may publish.

## Deploy: Cloudflare Workers

```bash
(cd web && bun install && bun run build)
cd crates/worker
wrangler d1 create note-publish        # put database_id into wrangler.toml
wrangler r2 bucket create note-publish
wrangler d1 migrations apply note-publish --remote
wrangler secret put OIDC_CLIENT_SECRET
wrangler deploy
```

Settings are in `[vars]` of `crates/worker/wrangler.toml`.

## Deploy: native

```bash
(cd web && bun install && bun run build)
cargo build --release -p note-publish-server
```

Environment:

| Variable             | Default                               |
| -------------------- | ------------------------------------- |
| `PUBLIC_URL`         | required                              |
| `OIDC_ISSUER`        | required                              |
| `OIDC_CLIENT_ID`     | required                              |
| `OIDC_CLIENT_SECRET` | required                              |
| `OIDC_ROLE`          | `publisher`                           |
| `OIDC_ROLE_CLAIM`    | `resource_access.{client_id}.roles`   |
| `SITE_NAME`          | `cofob share`                         |
| `OG_BRAND`           | `cfb shr`                             |
| `BIND`               | `0.0.0.0:8080`                        |
| `DATABASE_PATH`      | `data/db.sqlite`                      |
| `STORAGE`            | `fs` (or `s3`)                        |
| `STORAGE_PATH`       | `data/blobs`                          |
| `MAX_UPLOAD_BYTES`   | `104857600`                           |

With `STORAGE=s3`, set `AWS_BUCKET`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_REGION` and
`AWS_ENDPOINT` for any S3-compatible service.

## Obsidian plugin

```bash
cd plugin && bun install && bun run build
```

Copy `plugin/dist/main.js`, `manifest.json` and `styles.css` to
`<vault>/.obsidian/plugins/note-publish/`, then enable **Note Publish** in Community plugins.
In the plugin settings, click **Log in**.

Excalidraw drawings are published as SVG rendered by the Excalidraw plugin (with fonts and embedded
images). Without that plugin, the SVG from its auto-export next to the drawing is used.

## License

[cofob.dev License](https://cofob.dev/license/). See `LICENSE`.
