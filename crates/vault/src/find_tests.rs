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

fn left(unread: &[Unread]) -> Vec<String> {
    unread.iter().map(|u| format!("{}: {}", u.reason, u.paths.join(" "))).collect()
}

/// A file of this size that takes no room on most disks; its bytes are zeros, which is valid text.
fn sized(v: &Vault, p: &str, size: u64) {
    std::fs::File::options().write(true).create(true).truncate(false).open(v.root.join(p)).unwrap().set_len(size).unwrap();
}

#[test]
fn a_large_file_is_searched_but_not_changed() {
    let (_d, v) = vault(&[("a.md", "cat #pet\n- [ ] feed\n"), ("big.md", "cat #pet\n- [ ] feed\n"), ("huge.log", "cat")]);
    sized(&v, "big.md", MAX_FILE + 1);
    sized(&v, "huge.log", MAX_SEARCH + 1);
    let f = Find { text: "cat".into(), ..Default::default() };
    let found = v.find(&f, "dog", &HashSet::new()).unwrap();
    assert_eq!(found.files.iter().map(|f| (f.path.as_str(), f.big)).collect::<Vec<_>>(), [("a.md", false), ("big.md", true)]);
    assert_eq!((left(&found.unread), found.capped), (vec!["over 64 MB: huge.log".to_string()], false));
    let picks: Vec<Pick> = found.files.iter().map(|f| Pick { path: f.path.clone(), revision: f.revision.clone(), lines: vec![0] }).collect();
    let out = v.replace(&f, "dog", &picks).unwrap();
    assert_eq!((out.count, out.skipped[0].path.as_str()), (1, "big.md"));
    assert!(out.skipped[0].reason.contains("over 8 MB"), "{}", out.skipped[0].reason);

    let (tags, tasks) = (v.tags().unwrap(), v.tasks().unwrap());
    assert_eq!((tags.items.len(), left(&tags.unread)), (1, vec!["over 8 MB: big.md".to_string()]));
    assert_eq!((tasks.items.len(), left(&tasks.unread)), (1, vec!["over 8 MB: big.md".to_string()]));
    let out = v.retag("pet", Some("animal")).unwrap();
    assert_eq!((out.count, out.skipped.len(), out.skipped[0].path.as_str()), (1, 1, "big.md"));
}

#[test]
fn replacing_never_makes_a_file_too_big_to_edit() {
    let (_d, v) = vault(&[("a.md", "cat\n")]);
    let f = Find { text: "cat".into(), ..Default::default() };
    let found = v.find(&f, "", &HashSet::new()).unwrap();
    let out = v.replace(&f, &"x".repeat(MAX_FILE as usize + 1), &[Pick { path: "a.md".into(), revision: found.files[0].revision.clone(), lines: vec![0] }]).unwrap();
    assert_eq!((out.count, out.skipped.len(), read(&v, "a.md").as_str()), (0, 1, "cat\n"));
}

#[test]
fn what_there_was_no_time_for_is_named() {
    let (_d, v) = vault(&[("a.md", "cat"), ("big.js", "cat")]);
    sized(&v, "big.js", MAX_CODE + 1);
    let read = |budget| {
        let mut seen = Vec::new();
        let (all, unread) = v.each_text_within(budget, MAX_SEARCH, |_| true, |p, _| { seen.push(p.to_string()); true }).unwrap();
        assert!(all);
        (seen, left(&unread))
    };
    let hour = Duration::from_secs(3600);
    assert_eq!(read([hour, Duration::ZERO]), (vec!["a.md".to_string()], vec!["ran out of time: big.js".to_string()]));
    assert_eq!(read([Duration::ZERO, hour]), (vec![], vec!["ran out of time: a.md big.js".to_string()]));
    assert_eq!(read([hour, hour]).0, ["a.md", "big.js"]);

    let mut many = Vec::new();
    (0..500).for_each(|i| leave_out(&mut many, "ran out of time", &format!("{i}.md")));
    assert_eq!((many.len(), many[0].count, many[0].paths.len()), (1, 500, MAX_NAMED));
}

/// Makes a file fail to open while the returned value lives.
#[cfg(windows)]
fn closed(p: &std::path::Path) -> std::fs::File {
    std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::File::options().read(true), 0).open(p).unwrap()
}

#[cfg(unix)]
fn closed(p: &std::path::Path) -> std::fs::Permissions {
    let had = std::fs::metadata(p).unwrap().permissions();
    std::fs::set_permissions(p, std::os::unix::fs::PermissionsExt::from_mode(0o000)).unwrap();
    had
}

#[test]
fn files_that_fail_to_open_are_named() {
    let (_d, v) = vault(&[("a.md", "cat"), ("b.md", "cat")]);
    let _held = closed(&v.root.join("b.md"));
    if v.read_raw("b.md").is_ok() {
        return; // root reads everything
    }
    let found = v.find(&Find { text: "cat".into(), ..Default::default() }, "", &HashSet::new()).unwrap();
    assert_eq!((found.files.len(), left(&found.unread)), (1, vec!["couldn't be read: b.md".to_string()]));
}

#[test]
#[cfg(unix)]
fn folders_that_fail_to_open_are_named() {
    let (_d, v) = vault(&[("a.md", "cat #pet"), ("in/b.md", "cat #pet")]);
    std::fs::create_dir(v.root.join(".git")).unwrap();
    closed(&v.root.join("in"));
    closed(&v.root.join(".git")); // never looked in
    let free = |p: &str| std::fs::set_permissions(v.root.join(p), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    if v.read_raw("in/b.md").is_err() {
        let found = v.find(&Find { text: "cat".into(), ..Default::default() }, "", &HashSet::new()).unwrap();
        assert_eq!((found.files.len(), left(&found.unread)), (1, vec!["couldn't be read: in/".to_string()]));
        assert_eq!(v.retag("pet", None).unwrap().skipped[0].path, "in/");
    }
    free("in");
    free(".git");
}

#[test]
fn find_replace_and_undo() {
    let (_d, v) = vault(&[("a.md", "\u{FEFF}Cat cats\r\nno\r\ncat\r\n"), ("b.md", "cat\n")]);
    v.write_raw("latin.md", b"cat \xff").unwrap();
    let f = Find { text: "cat".into(), word: true, ..Default::default() };
    let found = v.find(&f, "dog", &HashSet::new()).unwrap();
    assert_eq!(left(&found.unread), ["not UTF-8 text: latin.md"]);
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
    assert_eq!(found.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["z.md", "a.ts", "big.js"]); // large files last
    let picks: Vec<Pick> = found.files.iter().map(|f| Pick { path: f.path.clone(), revision: f.revision.clone(), lines: vec![0] }).collect();
    let out = v.replace(&f, "sum", &picks).unwrap();
    assert_eq!(read(&v, "a.ts"), "// - [ ] later #work sum\r\n");
    v.undo_rewrite(&out.changed);
    assert_eq!(read(&v, "a.ts"), task);
    assert!(v.tags().unwrap().items.is_empty() && v.tasks().unwrap().items.is_empty()); // those are for notes
}

#[test]
fn tags_are_listed_renamed_and_removed() {
    let text = "---\n# kept\ntags: [Work/a, home] # work notes\nversion: 1.10\n---\n# Heading\n#work and `#work` http://x/#work [t](#work)\n```\n#work\n```\n<b style=\"c: #work\"> #workshop #1\n";
    let (_d, v) = vault(&[("n.md", text)]);
    let tags: Vec<String> = v.tags().unwrap().items.into_iter().map(|t| t.tag).collect();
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
    let t = v.tasks().unwrap().items;
    assert_eq!(t.iter().map(|t| (t.line, t.done, t.due.as_str())).collect::<Vec<_>>(), [(0, false, "2026-01-31"), (4, true, "2026-02-01"), (5, false, "2026-03-04")]);
    assert_eq!(toggle_task(text, 0, &t[0].raw, true).unwrap(), text.replacen("[ ]", "[x]", 1));
    assert!(toggle_task(text, 0, "- [ ] other", true).is_none());
}
