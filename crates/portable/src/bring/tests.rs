//! Fixtures are built here in the shape Notion exports: every name carries a 32-hex id,
//! links are percent-encoded, big exports are a zip of zips.
use std::io::{Cursor, Write};

use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::*;

const A: &str = "0123456789abcdef0123456789abcdef";
const B: &str = "11111111111111111111111111111111";
const C: &str = "22222222222222222222222222222222";

fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        zw.start_file(*name, SimpleFileOptions::default()).unwrap();
        zw.write_all(data).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

fn setup(zip: &[u8]) -> (tempfile::TempDir, tempfile::TempDir, Vault, Source) {
    let (d, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let v = Vault::open(d.path()).unwrap();
    let path = out.path().join("Export.zip");
    fs::write(&path, zip).unwrap();
    (d, out, v, Source::Notion(path))
}

fn text(v: &Vault, rel: &str) -> String {
    String::from_utf8(v.read_raw(rel).unwrap()).unwrap()
}

#[test]
fn markdown_and_csv_export() {
    let enc = |s: &str| s.replace(' ', "%20");
    let home = format!(
        "# Home\n\nNote: this stays text.\n\n[Road map]({})\n![shot]({})\n[web](https://x.dev/a%20b) [gone]({})\n```\n[code](Home%20{A}.md)\n```\n",
        enc(&format!("Home {A}/Road map {B}.md")),
        enc(&format!("Home {A}/Untitled (1).png")),
        enc(&format!("Lost page {C}.md")),
    );
    let row = "# Ship it\n\nStatus: Done\nTags: a, b\nOwner: Sam \"S\"\n\nBody: not a property.\n";
    let loose = "# Loose\n\nStatus: Done\nSomething: else\n";
    let part = zip_bytes(&[
        (&format!("Home {A}.md"), home.as_bytes()),
        (&format!("Home {A}/Road map {B}.md"), format!("# Road map\n\n[up](../Home%20{A}.md)\n").as_bytes()),
        (&format!("Home {A}/Untitled (1).png"), b"png"),
        (&format!("Home {A}/Tasks {C}.csv"), "\u{FEFF}Name,Status,Tags,Owner\nShip it,Done,\"a, b\",Sam\n".as_bytes()),
        (&format!("Home {A}/Tasks {C}_all.csv"), b"Name,Status,Tags,Owner\n"),
        (&format!("Home {A}/Tasks {C}/Ship it {A}.md"), row.as_bytes()),
        (&format!("Home {A}/Tasks {C}/Loose {B}.md"), loose.as_bytes()),
        // Same title twice, and names no computer wants.
        (&format!("Untitled {A}.md"), b"# Untitled\n\none\n"),
        (&format!("Untitled {B}.md"), b"# Untitled\n\ntwo\n"),
        (&format!("CON {A}.md"), b"# CON\n"),
        ("../evil.md", b"x"),
        (".hidden", b"x"),
    ]);
    let (_d, out, v, src) = setup(&zip_bytes(&[("Export-1-Part-1.zip", &part)]));
    assert!(is_notion(out.path().join("Export.zip").as_path()).unwrap());

    let dry = preview(&v, &src).unwrap();
    assert_eq!((dry.folder.as_str(), dry.pages, dry.databases, dry.files, dry.skipped.len()), ("Notion", 7, 1, 1, 2));
    assert!(!v.root.join("Notion").exists(), "a preview writes nothing");

    let res = bring(&v, &src).unwrap();
    assert_eq!((res.pages, res.databases, res.files, res.skipped.len()), (7, 1, 1, 2));
    let home = text(&v, "Notion/Home.md");
    assert!(home.contains("Note: this stays text.\n"), "{home}");
    assert!(home.contains("[Road map](Home/Road%20map.md)"), "{home}");
    assert!(home.contains("![shot](Home/Untitled%20%281%29.png)"), "{home}");
    assert!(home.contains("[web](https://x.dev/a%20b) [gone](Lost%20page.md)"), "{home}");
    assert!(home.contains(&format!("[code](Home%20{A}.md)")), "code is left alone: {home}");
    assert!(text(&v, "Notion/Home/Road map.md").contains("[up](../Home.md)"));
    assert_eq!(v.read_raw("Notion/Home/Untitled (1).png").unwrap(), b"png");
    assert_eq!(
        text(&v, "Notion/Home/Tasks/Ship it.md"),
        "---\nStatus: \"Done\"\ntags: [\"a\", \"b\"]\nOwner: \"Sam \\\"S\\\"\"\n---\n# Ship it\n\nBody: not a property.\n"
    );
    assert_eq!(v.read("Notion/Home/Tasks/Ship it.md").unwrap().0.tags, ["a", "b"]);
    assert_eq!(text(&v, "Notion/Home/Tasks/Loose.md"), loose);
    assert!(v.root.join("Notion/Home/Tasks.csv").is_file() && v.root.join("Notion/Home/Tasks_all.csv").is_file());
    assert_eq!(fs::read_to_string(v.root.join("Notion/Home/Tasks/Table.view.json")).unwrap(), "{\"view\": \"table\"}\n");
    assert!(text(&v, "Notion/Untitled.md").contains("one"));
    assert!(text(&v, "Notion/Untitled 2.md").contains("two"));
    assert!(v.root.join("Notion/_CON.md").is_file());

    // A second run goes beside the first.
    fs::write(v.root.join("Notion/Home.md"), "edited").unwrap();
    assert_eq!(bring(&v, &src).unwrap().folder, "Notion 2");
    assert_eq!(text(&v, "Notion/Home.md"), "edited");
    assert!(fs::read_dir(&v.root).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(".orbis-tmp-")));
}

#[test]
fn html_export_and_long_names() {
    let long = "w".repeat(200);
    let page = format!("<a href=\"Page%20{A}/Sub%20{B}.html\">s</a><img src=\"Page%20{A}/a%20b.png\">");
    let zip = zip_bytes(&[
        (&format!("Page {A}.html"), page.as_bytes()),
        // Some exports name the folder without the id.
        ("Page/Other.txt", b"t"),
        (&format!("Page {A}/Sub {B}.html"), b"<a href=\"../Page%200123456789abcdef0123456789abcdef.html\">up</a>"),
        (&format!("Page {A}/a b.png"), b"png"),
        (&format!("{long} {C}.html"), b"x"),
    ]);
    let (_d, _o, v, src) = setup(&zip);
    let res = bring(&v, &src).unwrap();
    assert_eq!((res.pages, res.files), (3, 2));
    assert_eq!(text(&v, "Notion/Page.html"), "<a href=\"Page/Sub.html\">s</a><img src=\"Page/a%20b.png\">");
    assert_eq!(text(&v, "Notion/Page/Sub.html"), "<a href=\"../Page.html\">up</a>");
    assert!(v.root.join("Notion/Page/Other.txt").is_file());
    assert!(v.root.join(format!("Notion/{}.html", "w".repeat(60))).is_file());
}

#[test]
fn refuses_too_much() {
    let mut found = Found::default();
    assert!(found.add(vec!["a".into()], MAX_BYTES, Loc::Disk("a".into())).is_ok());
    assert!(found.add(vec!["b".into()], 1, Loc::Disk("b".into())).is_err());
}

#[test]
fn orbis_zip_is_not_notion() {
    let (_d, o, _v, _s) = setup(&zip_bytes(&[("notes/a.md", b"a"), (".orbis/meta/pdfs/x.pdf.json", b"{}")]));
    assert!(!is_notion(&o.path().join("Export.zip")).unwrap());
}

#[test]
fn folder_is_copied_byte_for_byte() {
    let (d, src) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let v = Vault::open(d.path()).unwrap();
    let from = src.path().join("My notes");
    fs::create_dir_all(from.join("sub")).unwrap();
    fs::create_dir_all(from.join(".obsidian")).unwrap();
    fs::write(from.join(".obsidian/app.json"), "{}").unwrap();
    let body = format!("# A\r\n\r\n[b](sub/b%20{A}.md) %%c%%\r\n");
    fs::write(from.join("a.md"), &body).unwrap();
    fs::write(from.join(format!("sub/b {A}.md")), "b").unwrap();
    let source = Source::Folder(from);
    assert_eq!(preview(&v, &source).unwrap().pages, 2);
    let res = bring(&v, &source).unwrap();
    assert_eq!((res.folder.as_str(), res.pages, res.skipped.len()), ("My notes", 2, 0));
    assert_eq!(text(&v, "My notes/a.md"), body);
    assert!(v.root.join(format!("My notes/sub/b {A}.md")).is_file());
    assert_eq!(bring(&v, &source).unwrap().folder, "My notes 2");
    assert!(bring(&v, &Source::Folder(v.root.clone())).is_err());
}
