//! Obsidian-flavoured markdown renderer shared by the server, the Worker and the browser (WASM).

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write;

use comrak::nodes::{AstNode, NodeValue};
use comrak::{Anchorizer, Arena, Options, format_html, parse_document};
use serde::{Deserialize, Serialize};

#[cfg(feature = "wasm")]
mod wasm;

/// Description of one published version. Stored as `manifest.json` (plain or encrypted).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Manifest {
    pub title: String,
    /// Share path of the entry note.
    pub index: String,
    pub files: Vec<FileEntry>,
    /// md path → (link target as written → resolved share path).
    #[serde(default)]
    pub links: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    /// Real path inside the share.
    pub path: String,
    /// Storage id on the server (equals `path` for unencrypted shares).
    pub id: String,
    pub mime: String,
    #[serde(default)]
    pub size: u64,
}

impl Manifest {
    pub fn file(&self, path: &str) -> Option<&FileEntry> {
        self.files.iter().find(|f| f.path == path)
    }

    pub fn notes(&self) -> impl Iterator<Item = &FileEntry> {
        self.files.iter().filter(|f| is_note(&f.path))
    }

    /// Find the note that a URL tail (`Folder/Note` or an opaque id) points to.
    pub fn note_by_slug(&self, slug: &str) -> Option<&FileEntry> {
        if slug.is_empty() {
            return self.file(&self.index);
        }
        self.notes().find(|f| strip_md(&f.id) == slug)
    }

    fn resolve(&self, from: &str, target: &str) -> Option<&FileEntry> {
        let path = self.links.get(from)?.get(target)?;
        self.file(path)
    }
}

pub fn is_note(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

fn strip_md(id: &str) -> &str {
    id.strip_suffix(".md").unwrap_or(id)
}

/// URL prefix of the version being viewed, e.g. `/s/abc` or `/s/abc/v/3`.
pub fn note_url(m: &Manifest, base: &str, f: &FileEntry) -> String {
    if f.path == m.index {
        base.to_string()
    } else {
        format!("{base}/{}", encode_path(strip_md(&f.id)))
    }
}

pub fn asset_url(base: &str, f: &FileEntry) -> String {
    format!("{base}/-/f/{}", encode_path(&f.id))
}

fn encode_path(p: &str) -> String {
    let mut out = String::new();
    for b in p.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char);
            }
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn options() -> Options<'static> {
    let mut o = Options::default();
    let e = &mut o.extension;
    e.strikethrough = true;
    e.table = true;
    e.autolink = true;
    e.tasklist = true;
    e.footnotes = true;
    e.inline_footnotes = true;
    e.front_matter_delimiter = Some("---".into());
    e.ofm_callouts = true;
    e.ofm_comments = true;
    e.ofm_block_ids = true;
    e.math_dollars = true;
    e.math_code = true;
    e.wikilinks_title_after_pipe = true;
    e.highlight = true;
    e.header_id_prefix = Some(String::new());
    o.render.r#unsafe = true;
    o.render.tasklist_classes = true;
    o
}

/// Notes that `path` transcludes (`![[note]]`). Callers fetch them before `render_note`.
pub fn note_deps(m: &Manifest, path: &str, md: &str) -> Vec<String> {
    let arena = Arena::new();
    let opts = options();
    let root = parse_document(&arena, md, &opts);
    let mut out = Vec::new();
    for node in root.descendants() {
        if let NodeValue::WikiLink(ref l) = node.data().value
            && l.embed
            && let Some(f) = m.resolve(path, split_anchor(&l.url).0)
            && is_note(&f.path)
        {
            out.push(f.path.clone());
        }
    }
    out
}

/// Render note `path` to sanitized HTML. `md` returns note contents by share path.
pub fn render_note(
    m: &Manifest,
    base: &str,
    path: &str,
    md: &dyn Fn(&str) -> Option<String>,
) -> String {
    let mut seen = HashSet::new();
    sanitize(&render_inner(m, base, path, md, &mut seen))
}

fn render_inner(
    m: &Manifest,
    base: &str,
    path: &str,
    md: &dyn Fn(&str) -> Option<String>,
    seen: &mut HashSet<String>,
) -> String {
    let Some(src) = md(path) else {
        return String::new();
    };
    if !seen.insert(path.to_string()) || seen.len() > 8 {
        return String::new();
    }
    let arena = Arena::new();
    let opts = options();
    let root = parse_document(&arena, &src, &opts);
    let wikilinks: Vec<_> = root
        .descendants()
        .filter(|n| matches!(n.data().value, NodeValue::WikiLink(_)))
        .collect();
    for node in wikilinks {
        let NodeValue::WikiLink(link) = node.data().value.clone() else {
            continue;
        };
        let label = text_of(node);
        let (target, anchor) = split_anchor(&link.url);
        let file = m.resolve(path, target);
        let html = match (link.embed, file) {
            (true, Some(f)) if is_note(&f.path) => {
                let inner = render_inner(m, base, &f.path, md, seen);
                format!("<div class=\"internal-embed\">{inner}</div>")
            }
            (true, Some(f)) => embed_html(base, f, &label, &link.url),
            (false, Some(f)) => {
                let href = if is_note(&f.path) {
                    format!("{}{}", note_url(m, base, f), anchor_href(anchor))
                } else {
                    asset_url(base, f)
                };
                let text = if label == link.url {
                    display_name(&link.url)
                } else {
                    label
                };
                format!(
                    "<a class=\"internal-link\" href=\"{}\">{}</a>",
                    esc(&href),
                    esc(&text)
                )
            }
            (false, None) if target.is_empty() => {
                let text = if label == link.url {
                    anchor.unwrap_or("").to_string()
                } else {
                    label
                };
                format!(
                    "<a class=\"internal-link\" href=\"{}\">{}</a>",
                    esc(&anchor_href(anchor)),
                    esc(&text)
                )
            }
            (_, None) => {
                let text = if label == link.url {
                    display_name(&link.url)
                } else {
                    label
                };
                format!(
                    "<span class=\"internal-link is-unresolved\">{}</span>",
                    esc(&text)
                )
            }
        };
        replace(&arena, node, html);
    }
    rewrite_md_links(m, base, path, &arena, root);
    let texts: Vec<_> = root
        .descendants()
        .filter(|n| matches!(n.data().value, NodeValue::Text(ref t) if t.contains('#')))
        .filter(|n| {
            !n.ancestors()
                .any(|a| matches!(a.data().value, NodeValue::Link(_) | NodeValue::Heading(_)))
        })
        .collect();
    for node in texts {
        let NodeValue::Text(t) = node.data().value.clone() else {
            continue;
        };
        if let Some(html) = tags_html(&t) {
            replace(&arena, node, html);
        }
    }
    let mut out = String::new();
    format_html(root, &opts, &mut out).expect("fmt to String never fails");
    seen.remove(path);
    wrap_tables(&out)
}

/// Put markdown tables into a scroll container so wide tables never stretch the page.
fn wrap_tables(html: &str) -> String {
    html.replace(
        "<table>",
        "<div class=\"cf-table-container\" role=\"region\" tabindex=\"0\"><table class=\"cf-table\">",
    )
    .replace("</table>", "</table></div>")
}

/// Resolve relative `[x](file)` and `![x](file)` against the share, like wikilinks.
const INK_EDIT_URL: &str = "https://youtu.be/2arL1jh8ihA";

fn rewrite_md_links<'a>(
    m: &Manifest,
    base: &str,
    path: &str,
    arena: &'a Arena<'a>,
    root: &'a AstNode<'a>,
) {
    let nodes: Vec<_> = root
        .descendants()
        .filter(|n| matches!(n.data().value, NodeValue::Link(_) | NodeValue::Image(_)))
        .collect();
    for node in nodes {
        let (url, image) = match node.data().value {
            NodeValue::Link(ref l) => (l.url.clone(), false),
            NodeValue::Image(ref l) => (l.url.clone(), true),
            _ => continue,
        };
        // The Ink plugin puts an "Edit Writing/Drawing" link with a placeholder URL after embeds.
        if !image && url.starts_with(INK_EDIT_URL) {
            node.detach();
            continue;
        }
        if url.is_empty() || url.starts_with(['/', '#']) || url.contains(':') {
            continue;
        }
        let decoded = percent_decode(&url);
        let (target, anchor) = split_anchor(&decoded);
        let Some(f) = m.resolve(path, target) else {
            continue;
        };
        if image {
            // Obsidian sizes markdown images with `![alt|300](file)` or `![alt|300x200](file)`.
            let alt = text_of(node);
            let size = alt.rsplit_once('|').map_or("", |(_, s)| s);
            replace(arena, node, embed_html(base, f, size, ""));
            continue;
        }
        let href = if is_note(&f.path) {
            format!("{}{}", note_url(m, base, f), anchor_href(anchor))
        } else {
            asset_url(base, f)
        };
        if let NodeValue::Link(ref mut l) = node.data_mut().value {
            l.url = href;
        }
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn replace<'a>(arena: &'a Arena<'a>, node: &'a AstNode<'a>, html: String) {
    let ast = comrak::nodes::Ast::new(NodeValue::HtmlInline(html), node.data().sourcepos.start);
    let new = arena.alloc(AstNode::new(std::cell::RefCell::new(ast)));
    node.insert_before(new);
    node.detach();
}

fn text_of<'a>(node: &'a AstNode<'a>) -> String {
    node.descendants()
        .filter_map(|n| match n.data().value {
            NodeValue::Text(ref t) => Some(t.to_string()),
            _ => None,
        })
        .collect()
}

fn split_anchor(url: &str) -> (&str, Option<&str>) {
    match url.split_once('#') {
        Some((t, a)) => (t, Some(a)),
        None => (url, None),
    }
}

fn anchor_href(anchor: Option<&str>) -> String {
    match anchor {
        Some(a) if a.starts_with('^') => format!("#{a}"),
        Some(a) => format!("#{}", Anchorizer::new().anchorize(a)),
        None => String::new(),
    }
}

fn display_name(url: &str) -> String {
    let (t, a) = split_anchor(url);
    let name = t.rsplit('/').next().unwrap_or(t);
    let name = strip_md(name);
    match a {
        Some(a) if name.is_empty() => a.to_string(),
        Some(a) => format!("{name} > {a}"),
        None => name.to_string(),
    }
}

fn embed_html(base: &str, f: &FileEntry, label: &str, url: &str) -> String {
    let src = esc(&asset_url(base, f));
    let id = esc(&f.id);
    let name = esc(f.path.rsplit('/').next().unwrap_or(&f.path));
    // `![[img.png|300]]` or `![[img.png|300x200]]`
    let size = if label == url { "" } else { label };
    let (w, h) = size.split_once('x').unwrap_or((size, ""));
    let mut dims = String::new();
    if !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()) {
        let _ = write!(dims, " width=\"{w}\"");
        if !h.is_empty() && h.bytes().all(|b| b.is_ascii_digit()) {
            let _ = write!(dims, " height=\"{h}\"");
        }
    }
    let kind = f.mime.split('/').next().unwrap_or("");
    match kind {
        "image" => {
            // Drawings from Excalidraw and Ink get a dark-mode treatment in CSS.
            let class = if f.path.ends_with(".excalidraw.svg") {
                " class=\"excalidraw\""
            } else if f.path.ends_with(".ink.svg") {
                " class=\"ink\""
            } else {
                ""
            };
            format!(
                "<img{class} src=\"{src}\" data-asset=\"{id}\" alt=\"{name}\" loading=\"lazy\"{dims}>"
            )
        }
        "video" => format!(
            "<video src=\"{src}\" data-asset=\"{id}\" controls preload=\"metadata\"{dims}></video>"
        ),
        "audio" => format!(
            "<audio src=\"{src}\" data-asset=\"{id}\" controls preload=\"metadata\"></audio>"
        ),
        _ => format!(
            "<a class=\"file-embed\" href=\"{src}\" data-asset=\"{id}\" download=\"{name}\">{name}</a>"
        ),
    }
}

/// Turn `#tag` words into tag spans. Returns `None` when there are no tags.
fn tags_html(t: &str) -> Option<String> {
    let mut out = String::new();
    let mut found = false;
    let mut prev_space = true;
    let mut chars = t.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '#' && prev_space {
            let rest = &t[i + 1..];
            let len: usize = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
                .map(char::len_utf8)
                .sum();
            let tag = &rest[..len];
            if !tag.is_empty() && !tag.chars().all(|c| c.is_ascii_digit()) {
                let _ = write!(out, "<span class=\"tag\">#{}</span>", esc(tag));
                found = true;
                for _ in 0..tag.chars().count() {
                    chars.next();
                }
                prev_space = false;
                continue;
            }
        }
        out.push_str(&esc(&c.to_string()));
        prev_space = c.is_whitespace() || matches!(c, '(' | '[');
    }
    found.then_some(out)
}

pub fn sanitize(html: &str) -> String {
    ammonia::Builder::default()
        .add_tags([
            "video",
            "audio",
            "source",
            "details",
            "summary",
            "input",
            "mark",
            "section",
            "figure",
            "figcaption",
        ])
        .add_generic_attributes(["class", "id", "align", "width", "height"])
        .add_generic_attribute_prefixes(["data-"])
        .add_tag_attributes(
            "video",
            ["src", "controls", "preload", "poster", "loop", "muted"],
        )
        .add_tag_attributes("audio", ["src", "controls", "preload", "loop"])
        .add_tag_attributes("source", ["src", "type"])
        .add_tag_attributes("img", ["loading"])
        .add_tag_attributes("a", ["download"])
        .add_tag_attributes("input", ["type", "checked", "disabled"])
        .add_tag_attributes("details", ["open"])
        .add_tag_attributes("div", ["role", "tabindex"])
        .add_tag_attributes("ol", ["start"])
        .add_tag_attributes("code", ["class"])
        .add_tag_attribute_values("input", "type", ["checkbox"])
        .clean(html)
        .to_string()
}

/// Line diff of two texts as HTML table rows-like markup.
pub fn diff_html(old: &str, new: &str) -> String {
    use similar::{ChangeTag, TextDiff};
    let diff = TextDiff::from_lines(old, new);
    let mut out = String::from("<pre class=\"diff\">");
    for group in diff.grouped_ops(3) {
        out.push_str("<span class=\"diff-hunk\">⋯</span>\n");
        for op in group {
            for change in diff.iter_changes(&op) {
                let (class, sign) = match change.tag() {
                    ChangeTag::Delete => ("diff-del", '-'),
                    ChangeTag::Insert => ("diff-ins", '+'),
                    ChangeTag::Equal => ("diff-eq", ' '),
                };
                let line = change.value().trim_end_matches('\n');
                let _ = writeln!(out, "<span class=\"{class}\">{sign} {}</span>", esc(line));
            }
        }
    }
    out.push_str("</pre>");
    out
}

/// Plain-text excerpt for `og:description`.
pub fn excerpt(md: &str, max: usize) -> String {
    let body = md
        .strip_prefix("---\n")
        .and_then(|r| r.split_once("\n---").map(|(_, b)| b))
        .unwrap_or(md);
    let text: String = body
        .lines()
        .map(str::trim)
        .filter(|l| {
            !l.is_empty() && !l.starts_with('#') && !l.starts_with("![") && !l.starts_with("```")
        })
        .flat_map(|l| l.chars().chain([' ']))
        .filter(|c| !matches!(c, '*' | '_' | '=' | '[' | ']' | '`' | '>'))
        .collect();
    let text = text.trim();
    match text.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests;
