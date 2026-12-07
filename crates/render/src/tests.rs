use super::*;

fn manifest() -> Manifest {
    let f = |path: &str, mime: &str| FileEntry {
        path: path.into(),
        id: path.into(),
        mime: mime.into(),
        size: 0,
    };
    let mut links = BTreeMap::new();
    links.insert(
        "Index.md".to_string(),
        BTreeMap::from([
            ("Other".to_string(), "Sub/Other.md".to_string()),
            ("img.png".to_string(), "img.png".to_string()),
            ("clip.mp4".to_string(), "clip.mp4".to_string()),
            ("doc.pdf".to_string(), "doc.pdf".to_string()),
            ("Sub/Other.md".to_string(), "Sub/Other.md".to_string()),
        ]),
    );
    Manifest {
        title: "T".into(),
        index: "Index.md".into(),
        files: vec![
            f("Index.md", "text/markdown"),
            f("Sub/Other.md", "text/markdown"),
            f("img.png", "image/png"),
            f("clip.mp4", "video/mp4"),
            f("doc.pdf", "application/pdf"),
        ],
        links,
    }
}

fn render(md: &str) -> String {
    let m = manifest();
    let md = md.to_string();
    render_note(&m, "/s/x", "Index.md", &|p| match p {
        "Index.md" => Some(md.clone()),
        "Sub/Other.md" => Some("# Other\n\nembedded body".into()),
        _ => None,
    })
}

#[test]
fn wikilinks() {
    let h = render("[[Other]] and [[Other#My Head|alias]] and [[Missing]]");
    assert!(h.contains(r#"href="/s/x/Sub/Other""#), "{h}");
    assert!(h.contains(r#"href="/s/x/Sub/Other#my-head""#), "{h}");
    assert!(h.contains(">alias</a>"), "{h}");
    assert!(h.contains("is-unresolved"), "{h}");
}

#[test]
fn embeds() {
    let h = render("![[img.png|300]]\n\n![[clip.mp4]]\n\n![[doc.pdf]]\n\n![[Other]]");
    assert!(
        h.contains(r#"<img src="/s/x/-/f/img.png""#) && h.contains(r#"width="300""#),
        "{h}"
    );
    assert!(h.contains("<video"), "{h}");
    assert!(h.contains(r#"download="doc.pdf""#), "{h}");
    assert!(h.contains("embedded body"), "{h}");
}

#[test]
fn obsidian_syntax() {
    let h = render(
        "---\ntitle: x\n---\n> [!warning]- Title\n> body\n\n==hi== %%secret%% #tag $x^2$\n\npara ^blk",
    );
    assert!(h.contains(r#"data-callout="warning""#), "{h}");
    assert!(h.contains("<mark>hi</mark>"), "{h}");
    assert!(!h.contains("secret") && !h.contains("title: x"), "{h}");
    assert!(h.contains(r#"<span class="tag">#tag</span>"#), "{h}");
    assert!(h.contains("data-math-style"), "{h}");
    assert!(h.contains(r#"id="^blk""#), "{h}");
}

#[test]
fn excalidraw_drawing() {
    let mut m = manifest();
    m.files.push(FileEntry {
        path: "D.excalidraw.svg".into(),
        id: "D.excalidraw.svg".into(),
        mime: "image/svg+xml".into(),
        size: 0,
    });
    m.links
        .get_mut("Index.md")
        .unwrap()
        .insert("D.excalidraw".into(), "D.excalidraw.svg".into());
    let h = render_note(&m, "/s/x", "Index.md", &|_| {
        Some("![[D.excalidraw|400]]".into())
    });
    assert!(
        h.contains(r#"<img class="excalidraw" src="/s/x/-/f/D.excalidraw.svg""#)
            && h.contains(r#"width="400""#),
        "{h}"
    );
}

#[test]
fn ink_embed() {
    let mut m = manifest();
    m.files.push(FileEntry {
        path: "Ink/Writing/a.ink.svg".into(),
        id: "Ink/Writing/a.ink.svg".into(),
        mime: "image/svg+xml".into(),
        size: 0,
    });
    m.links.get_mut("Index.md").unwrap().insert(
        "Ink/Writing/a.ink.svg".into(),
        "Ink/Writing/a.ink.svg".into(),
    );
    let md = " ![InkWriting](<Ink/Writing/a.ink.svg>) [Edit Writing](https://youtu.be/2arL1jh8ihA?type=inkWriting)";
    let h = render_note(&m, "/s/x", "Index.md", &|_| Some(md.into()));
    assert!(
        h.contains(r#"<img class="ink" src="/s/x/-/f/Ink/Writing/a.ink.svg""#),
        "{h}"
    );
    assert!(
        !h.contains("Edit Writing") && !h.contains("youtu.be"),
        "{h}"
    );

    let md = "1. item\n   ![Ink|823](<Ink/Writing/a.ink.svg>)";
    let sized = render_note(&m, "/s/x", "Index.md", &|_| Some(md.into()));
    assert!(
        sized.contains(r#"width="823""#) && sized.contains("<li>"),
        "{sized}"
    );
}

#[test]
fn wraps_tables() {
    let h = render("| a | b |\n|---|---|\n| 1 | 2 |");
    assert!(
        h.contains(
            r#"<div class="cf-table-container" role="region" tabindex="0"><table class="cf-table">"#
        ),
        "{h}"
    );
    assert!(h.contains("</table></div>"), "{h}");
}

#[test]
fn sanitizes() {
    let h = render(
        "<script>alert(1)</script><img src=x onerror=alert(1)> <a href=\"javascript:x\">a</a>",
    );
    assert!(
        !h.contains("<script") && !h.contains("onerror") && !h.contains("javascript:"),
        "{h}"
    );
}

#[test]
fn self_embed_does_not_loop() {
    let mut m = manifest();
    m.links
        .get_mut("Index.md")
        .unwrap()
        .insert("Index".into(), "Index.md".into());
    let h = render_note(&m, "/s/x", "Index.md", &|_| Some("a ![[Index]]".into()));
    assert!(h.contains('a'));
}

#[test]
fn diff_and_excerpt() {
    let d = diff_html("a\nb\n", "a\nc\n");
    assert!(d.contains("diff-del") && d.contains("diff-ins"));
    assert_eq!(
        excerpt("---\nx: 1\n---\n# H\nHello **world**", 100),
        "Hello world"
    );
}

#[test]
fn markdown_links() {
    let h =
        render("[o](Sub/Other.md#Head) ![alt](img.png) [ext](https://x.y/a.png) ![v](clip.mp4)");
    assert!(h.contains(r#"href="/s/x/Sub/Other#head""#), "{h}");
    assert!(
        h.contains(r#"<img src="/s/x/-/f/img.png" data-asset="img.png""#),
        "{h}"
    );
    assert!(h.contains(r#"href="https://x.y/a.png""#), "{h}");
    assert!(h.contains("<video"), "{h}");
}
