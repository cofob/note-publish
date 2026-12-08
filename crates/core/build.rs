//! Embed the `SvelteKit` shell (`web/build/200.html`). Without a frontend build a minimal
//! placeholder keeps the server compiling.

use std::path::PathBuf;

const PLACEHOLDER: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><!--np:head--></head>\
<body><p>The frontend is not built. Run <code>bun run build</code> in <code>web/</code>.</p></body></html>";

fn main() {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let src = dir.join("../../web/build/200.html");
    println!("cargo:rerun-if-changed={}", src.display());
    let html = std::fs::read_to_string(&src).unwrap_or_else(|_| PLACEHOLDER.into());
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("out dir")).join("shell.html");
    std::fs::write(out, html).expect("write shell");

    // URL of the hashed WASM renderer, preloaded on encrypted pages.
    let assets = dir.join("../../web/build/_app/immutable/assets");
    println!("cargo:rerun-if-changed={}", assets.display());
    let wasm = std::fs::read_dir(&assets)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .find(|n| {
            n.starts_with("note_publish_render_bg")
                && std::path::Path::new(n)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("wasm"))
        })
        .map_or_else(String::new, |n| format!("/_app/immutable/assets/{n}"));
    println!("cargo:rustc-env=NP_WASM_URL={wasm}");
}
