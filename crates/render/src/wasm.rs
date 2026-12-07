use wasm_bindgen::prelude::*;

use crate::Manifest;

fn manifest(json: &str) -> Result<Manifest, JsError> {
    serde_json::from_str(json).map_err(|e| JsError::new(&e.to_string()))
}

/// `notes` is a JS object: share path → markdown.
#[wasm_bindgen(js_name = renderNote)]
pub fn render_note(
    manifest_json: &str,
    base: &str,
    path: &str,
    notes: JsValue,
) -> Result<String, JsError> {
    let m = manifest(manifest_json)?;
    let notes: std::collections::HashMap<String, String> = serde_wasm_bindgen::from_value(notes)?;
    Ok(crate::render_note(&m, base, path, &|p| {
        notes.get(p).cloned()
    }))
}

#[wasm_bindgen(js_name = noteDeps)]
pub fn note_deps(manifest_json: &str, path: &str, md: &str) -> Result<Vec<String>, JsError> {
    Ok(crate::note_deps(&manifest(manifest_json)?, path, md))
}

#[wasm_bindgen(js_name = diffHtml)]
pub fn diff_html(old: &str, new: &str) -> String {
    crate::diff_html(old, new)
}
