use super::*;
use orbis_vault::Card;
use std::collections::BTreeMap;

fn vault() -> (tempfile::TempDir, Vault) {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    (d, v)
}

fn card(path: &str, summary: &str) -> Card {
    Card { path: path.into(), summary: summary.into(), ..Card::default() }
}

/// path → (bytes, mtime in seconds)
fn snapshot(v: &Vault) -> BTreeMap<String, (Vec<u8>, u64)> {
    let mut out = BTreeMap::new();
    v.walk(|rel, m| {
        let t = m.modified()?.duration_since(UNIX_EPOCH)?.as_secs();
        out.insert(rel.clone(), (v.read_raw(&rel)?, t));
        Ok(())
    })
    .unwrap();
    out
}

fn zip_of(dir: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
    let path = dir.join("in.zip");
    let mut zw = ZipWriter::new(File::create(&path).unwrap());
    for (name, data) in entries {
        zw.start_file(*name, SimpleFileOptions::default()).unwrap();
        zw.write_all(data).unwrap();
    }
    zw.finish().unwrap();
    path
}

#[test]
fn round_trip() {
    let ((_a, a), (_b, b)) = (vault(), vault());
    a.write(card("notes/n.md", "portable note"), b"hello [[p]]").unwrap();
    a.write(card("pdfs/p.pdf", "a pdf card"), b"%PDF-1.4 binary\x00\x01").unwrap();
    a.write(card("pdfs/p.pdf", "a pdf card"), b"%PDF-1.4 binary\x00\x02").unwrap(); // leaves history
    fs::create_dir_all(a.root.join("images/deep")).unwrap();
    fs::write(a.root.join("images/deep/i.png"), b"\x89PNG").unwrap();
    fs::write(a.root.join(".orbis/index.db"), b"cache").unwrap();
    let old = UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    File::options().write(true).open(a.root.join("notes/n.md")).unwrap().set_modified(old).unwrap();

    let out = tempfile::tempdir().unwrap();
    let zip_path = out.path().join("orbis.zip");
    assert_eq!(export(&a, &zip_path).unwrap(), 4); // 3 files + 1 pdf sidecar
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1, "temp file left behind");
    let zip = ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
    assert!(zip.file_names().map(Result::unwrap).all(|n| !n.contains("index.db") && !n.contains("history")));

    let res = import(&b, &zip_path).unwrap();
    assert_eq!((res.added, res.unchanged), (4, 0));
    assert_eq!(snapshot(&a), snapshot(&b));
    assert_eq!(b.read("pdfs/p.pdf").unwrap().0.summary, "a pdf card");

    // Again: nothing changes. Edited files are kept and the incoming copies
    // renamed, the pdf's card going along with it.
    fs::write(b.root.join("notes/n.md"), "local edit").unwrap();
    b.write(card("pdfs/p.pdf", "local card"), b"local pdf").unwrap();
    let res = import(&b, &zip_path).unwrap();
    assert_eq!(res.renamed, ["notes/n (imported).md", "pdfs/p (imported).pdf"]);
    assert_eq!((res.added, res.unchanged), (3, 1));
    assert_eq!(b.read_raw("notes/n.md").unwrap(), b"local edit");
    assert_eq!(b.read("pdfs/p.pdf").unwrap().0.summary, "local card");
    assert_eq!(b.read("pdfs/p (imported).pdf").unwrap().0.summary, "a pdf card");
    assert!(snapshot(&b).keys().all(|k| !k.contains(".orbis-tmp-")));
}

#[test]
fn export_inside_the_vault_leaves_itself_out() {
    let (_d, v) = vault();
    fs::write(v.root.join("files/a.txt"), "a").unwrap();
    let dest = v.root.join("files/backup.zip");
    assert_eq!(export(&v, &dest).unwrap(), 1);
    assert_eq!(export(&v, &dest).unwrap(), 1); // over the previous one
}

/// What a link leads to isn't in the folder, and may be private.
#[test]
fn a_linked_card_is_not_exported() {
    let (d, v) = vault();
    let out = tempfile::tempdir().unwrap();
    fs::write(out.path().join("private"), "private").unwrap();
    fs::write(v.root.join("files/a.txt"), "a").unwrap();
    let (to, link) = (out.path().join("private"), d.path().join(META_DIR).join("meta/x.json"));
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, link).unwrap();
    #[cfg(windows)]
    if std::os::windows::fs::symlink_file(to, link).is_err() {
        return; // Windows lets only some people make them
    }
    assert_eq!(export(&v, &out.path().join("out.zip")).unwrap(), 1);
}

#[test]
fn failed_export_leaves_nothing() {
    let (_d, v) = vault();
    let out = tempfile::tempdir().unwrap();
    let dest = out.path().join("taken");
    fs::create_dir_all(dest.join("x")).unwrap(); // the final rename can't succeed
    assert!(export(&v, &dest).is_err());
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
}

#[test]
fn leaves_out_unsafe_names() {
    for bad in [
        "../evil.txt",
        "notes/../../evil.txt",
        ".orbis/index.db",
        "/abs.txt",
        r"notes\..\..\x",
        ".orbis/meta/../../x",
        ".orbis/meta/../x.json",
        ".orbis/meta/notes/x",
        ".orbis/history/x",
    ] {
        let (_v, v) = vault();
        let d = tempfile::tempdir().unwrap();
        let zip = zip_of(d.path(), &[("notes/good.md", b"ok"), (bad, b"x")]);
        let res = import(&v, &zip).unwrap();
        assert_eq!((res.added, res.skipped), (1, vec![bad.to_string()]));
        assert_eq!(snapshot(&v).keys().collect::<Vec<_>>(), ["notes/good.md"]);
        assert!(!d.path().join("evil.txt").exists());
    }
}

#[test]
fn cap_counts_real_bytes() {
    let (_d, v) = vault();
    let out = tempfile::tempdir().unwrap();
    let zip = zip_of(out.path(), &[("files/a", &[0; 600]), ("files/b", &[0; 600])]);
    assert!(import_capped(&v, &zip, 1000).is_err());
    assert_eq!(snapshot(&v).keys().collect::<Vec<_>>(), ["files/a"]);
}

/// Linux can't be told when a file was made.
#[test]
#[cfg(any(windows, target_os = "macos"))]
fn an_export_clears_away_what_a_killed_one_left() {
    #[cfg(target_os = "macos")]
    use std::os::macos::fs::FileTimesExt;
    #[cfg(windows)]
    use std::os::windows::fs::FileTimesExt;
    let (_d, v) = vault();
    let out = tempfile::tempdir().unwrap();
    let [old, fresh] = [".orbis-tmp-aB3xY9", ".orbis-tmp-Zz81Qp"].map(|p| out.path().join(p));
    for p in [&old, &fresh] {
        fs::write(p, "half a zip").unwrap();
    }
    let then = SystemTime::now() - Duration::from_secs(8 * 24 * 60 * 60);
    File::options().write(true).open(&old).unwrap().set_times(fs::FileTimes::new().set_modified(then).set_created(then)).unwrap();
    export(&v, &out.path().join("orbis.zip")).unwrap();
    assert!(!old.exists() && fresh.exists() && out.path().join("orbis.zip").exists());
}
