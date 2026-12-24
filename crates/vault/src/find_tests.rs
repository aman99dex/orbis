use super::*;

fn vault(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    for (p, t) in files {
        v.write_raw(p, t.as_bytes()).unwrap();
    }
    (dir, v)
}

fn read(v: &Vault, p: &str) -> String {
    String::from_utf8(v.read_raw(p).unwrap()).unwrap()
}

#[test]
fn find_replace_and_undo() {
    let (_d, v) = vault(&[("a.md", "\u{FEFF}Cat cats\r\nno\r\ncat\r\n"), ("b.md", "cat\n")]);
    v.write_raw("latin.md", b"cat \xff").unwrap();
    let f = Find { text: "cat".into(), word: true, ..Default::default() };
    let found = v.find(&f, "dog", &HashSet::new()).unwrap();
    assert_eq!(found.unreadable, ["latin.md"]);
    assert_eq!(found.files[0].hits.iter().map(|h| h.line).collect::<Vec<_>>(), [0, 2]);
    let picks: Vec<Pick> = found.files.iter().map(|f| Pick { path: f.path.clone(), revision: f.revision.clone(), lines: vec![0] }).collect();
    v.write_raw("b.md", b"cat changed\n").unwrap();
    let out = v.replace(&f, "dog", &picks).unwrap();
    assert_eq!((out.count, out.skipped[0].path.as_str()), (1, "b.md"));
    assert_eq!(read(&v, "a.md"), "\u{FEFF}dog cats\r\nno\r\ncat\r\n");
    assert_eq!(v.undo_rewrite(&out.changed).count, 1);
    assert_eq!(read(&v, "a.md"), "\u{FEFF}Cat cats\r\nno\r\ncat\r\n");

    let re = Find { text: r"(c)(at)".into(), regex: true, case: true, ..Default::default() };
    assert_eq!(v.find(&re, "$2$1", &HashSet::new()).unwrap().files[0].hits[0].pieces[0].new, "atc");
    assert!(v.find(&Find { text: "(".into(), regex: true, ..Default::default() }, "", &HashSet::new()).is_err());
}

#[test]
fn code_is_searched_after_the_notes() {
    let task = "// - [ ] later #work total\r\n";
    let (_d, v) = vault(&[("a.ts", task), ("z.md", "total\n"), ("d.excalidraw", "total"), ("p.png", "total")]);
    v.write_raw("big.js", "total\n".repeat(200_000).as_bytes()).unwrap();
    let f = Find { text: "total".into(), ..Default::default() };
    let found = v.find(&f, "sum", &HashSet::new()).unwrap();
    assert_eq!(found.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["z.md", "a.ts"]);
    let picks: Vec<Pick> = found.files.iter().map(|f| Pick { path: f.path.clone(), revision: f.revision.clone(), lines: vec![0] }).collect();
    let out = v.replace(&f, "sum", &picks).unwrap();
    assert_eq!(read(&v, "a.ts"), "// - [ ] later #work sum\r\n");
    v.undo_rewrite(&out.changed);
    assert_eq!(read(&v, "a.ts"), task);
    assert!(v.tags().unwrap().is_empty() && v.tasks().unwrap().is_empty()); // those are for notes
}

#[test]
fn tags_are_listed_renamed_and_removed() {
    let text = "---\n# kept\ntags: [Work/a, home] # work notes\nversion: 1.10\n---\n# Heading\n#work and `#work` http://x/#work [t](#work)\n```\n#work\n```\n<b style=\"c: #work\"> #workshop #1\n";
    let (_d, v) = vault(&[("n.md", text)]);
    let tags: Vec<String> = v.tags().unwrap().into_iter().map(|t| t.tag).collect();
    assert_eq!(tags, ["home", "work", "Work/a", "workshop"]);
    let out = v.retag("work", Some("job")).unwrap();
    assert_eq!(out.count, 2);
    assert_eq!(read(&v, "n.md"), text.replace("Work/a", "job/a").replace("\n#work and", "\n#job and"));
    v.undo_rewrite(&out.changed);
    assert_eq!(read(&v, "n.md"), text);
    // Merge: one entry remains; remove: the space goes too.
    v.retag("home", Some("work/a")).unwrap();
    assert_eq!(front_tags(&read(&v, "n.md")), ["Work/a"]);
    assert!(read(&v, "n.md").contains("version: 1.10"));
    v.retag("workshop", None).unwrap();
    assert!(read(&v, "n.md").contains("\"> #1\n"));
    assert!(v.retag("work", Some("no spaces")).is_err());
}

#[test]
fn tasks_and_ticking() {
    let text = "- [ ] a due: 2026-01-31\r\n```\n- [ ] code\n```\n> 1. [x] b 📅 2026-02-01\n- [ ] c @2026-03-04\n";
    let (_d, v) = vault(&[("t.md", text)]);
    let t = v.tasks().unwrap();
    assert_eq!(t.iter().map(|t| (t.line, t.done, t.due.as_str())).collect::<Vec<_>>(), [(0, false, "2026-01-31"), (4, true, "2026-02-01"), (5, false, "2026-03-04")]);
    assert_eq!(toggle_task(text, 0, &t[0].raw, true).unwrap(), text.replacen("[ ]", "[x]", 1));
    assert!(toggle_task(text, 0, "- [ ] other", true).is_none());
}
