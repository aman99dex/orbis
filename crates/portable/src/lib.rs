//! Moves a whole Orbis between machines as one zip. The zip holds the content
//! folders plus .orbis/meta (cards); the index and history stay behind.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use orbis_vault::{META_DIR, TEMP, Vault, split_ext, tidy_exports};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

mod bring;
pub use bring::{Brought, Skipped, Source, bring, is_notion, preview};

/// Caps total uncompressed bytes so a hostile zip can't fill the disk.
// ponytail: fixed 8 GiB; make it a flag if real vaults get bigger.
const MAX_IMPORT: u64 = 8 << 30;

/// What an import did.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Imported {
    pub added: usize,
    pub unchanged: usize,
    /// Conflicts, saved next to the existing file.
    pub renamed: Vec<String>,
    /// Names this computer can't store, or that point outside the folder; left out.
    pub skipped: Vec<String>,
}

/// Writes every content file and card into `dest`; returns how many.
pub fn export(v: &Vault, dest: &Path) -> Result<usize> {
    let dir = dest.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    // Hidden name: the walk skips it if dest is inside the vault. Dropped (and
    // so removed) unless it gets all the way to the rename.
    let tmp = temp_in(dir).with_context(|| format!("create {}", dest.display()))?;
    // An older export at dest must not be packed into the new one.
    let old = fs::canonicalize(dest).ok();
    let meta_root = v.root.join(META_DIR).join("meta");

    let mut files = Vec::new();
    v.walk(|rel, _| {
        let abs = v.root.join(&rel);
        if old.is_none() || fs::canonicalize(&abs).ok() != old {
            files.push((abs, rel));
        }
        Ok(())
    })?;
    sidecars(&meta_root, &format!("{META_DIR}/meta"), &mut files)?;

    let mut zw = ZipWriter::new(BufWriter::new(tmp));
    for (abs, name) in &files {
        add(&mut zw, abs, name).with_context(|| format!("export {name}"))?;
    }
    let tmp = zw.finish()?.into_inner().map_err(|e| e.into_error())?;
    tmp.as_file().sync_all()?;
    tmp.persist(dest).with_context(|| format!("save {}", dest.display()))?;
    tidy_exports(dir, SystemTime::now());
    Ok(files.len())
}

fn sidecars(dir: &Path, prefix: &str, out: &mut Vec<(PathBuf, String)>) -> Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        let rel = format!("{prefix}/{name}");
        let kind = e.file_type()?;
        if kind.is_symlink() {
            continue; // it leads to something that isn't in this folder
        }
        if kind.is_dir() {
            sidecars(&e.path(), &rel, out)?;
        } else if name.ends_with(".json") && !name.starts_with(TEMP) {
            out.push((e.path(), rel));
        }
    }
    Ok(())
}

fn add<W: Write + Seek>(zw: &mut ZipWriter<W>, abs: &Path, name: &str) -> Result<()> {
    let mut src = File::open(abs)?;
    let meta = src.metadata()?;
    let secs = meta.modified()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let opts = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(meta.len() >= u64::from(u32::MAX) - (1 << 20))
        // UTC seconds; the zip's own date field has no time zone.
        .with_extended_timestamp(Some(secs.try_into().unwrap_or(u32::MAX)), None, None)?;
    zw.start_file(name, opts)?;
    io::copy(&mut src, zw)?;
    Ok(())
}

/// Merges a zip into the vault, never overwriting. Run `Index::sync` afterwards.
/// An identical file is skipped; a different one is saved as
/// "name (imported).ext", and its card follows it.
pub fn import(v: &Vault, src: &Path) -> Result<Imported> {
    import_capped(v, src, MAX_IMPORT)
}

fn import_capped(v: &Vault, src: &Path, cap: u64) -> Result<Imported> {
    let file = File::open(src).with_context(|| format!("open {}", src.display()))?;
    let mut zip = ZipArchive::new(BufReader::new(file))?;

    // Check every name before writing anything.
    let meta_prefix = format!("{META_DIR}/meta/");
    let (mut content, mut cards) = (Vec::new(), Vec::new());
    let mut res = Imported::default();
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name()?.into_owned();
        let card_of = name.strip_prefix(&meta_prefix);
        let path = match card_of {
            Some(p) => p.strip_suffix(".json"),
            None => Some(&*name),
        };
        let rel = path
            .and_then(|p| v.resolve(p).ok()) // rejects ../, absolute and hidden paths
            .and_then(|abs| v.rel(&abs).ok());
        let Some(rel) = rel else {
            res.skipped.push(name);
            continue;
        };
        if card_of.is_some() { cards.push((i, rel)) } else { content.push((i, rel)) }
    }

    let mut left = cap;
    let mut moved: HashMap<String, String> = HashMap::new();
    // Content first, so each card knows where its file ended up.
    let entries = content.into_iter().map(|e| (e, false)).chain(cards.into_iter().map(|e| (e, true)));
    for ((i, rel), is_card) in entries {
        let target = if is_card { v.sidecar_path(moved.get(&rel).unwrap_or(&rel))? } else { v.resolve(&rel)? };
        let dir = target.parent().context("no parent folder")?;
        fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;

        let mut entry = zip.by_index(i)?;
        let mtime = modified(&entry);
        let mut tmp = temp_in(dir)?;
        // One byte past the budget shows it was exceeded, whatever the headers claim.
        let n = io::copy(&mut (&mut entry).take(left + 1), tmp.as_file_mut()).with_context(|| format!("unpack {rel}"))?;
        left = left.checked_sub(n).with_context(|| format!("zip expands to more than {} GiB; refusing", cap >> 30))?;
        if let Some(t) = mtime {
            tmp.as_file().set_modified(t)?;
        }

        let mut dest = target;
        if dest.exists() {
            if dest.is_file() && same(tmp.path(), &dest)? {
                res.unchanged += 1;
                continue;
            }
            if is_card {
                continue; // keep the local card
            }
            let (stem, ext) = split_ext(&rel);
            let new = v.free_path(&format!("{stem} (imported){ext}"));
            dest = v.resolve(&new)?;
            moved.insert(rel.clone(), new.clone());
            res.renamed.push(new);
        }
        tmp.persist_noclobber(&dest).with_context(|| format!("save {}", dest.display()))?;
        res.added += 1;
    }
    Ok(res)
}

fn temp_in(dir: &Path) -> io::Result<NamedTempFile> {
    let mut b = tempfile::Builder::new();
    b.prefix(TEMP);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        b.permissions(fs::Permissions::from_mode(0o644));
    }
    b.tempfile_in(dir)
}

/// The UTC timestamp field if present (Go and Orbis both write it), else the
/// zip's date field read as UTC.
fn modified<R: Read>(entry: &zip::read::ZipFile<'_, R>) -> Option<SystemTime> {
    let exact = entry.extra_data_fields().find_map(|f| match f {
        zip::ExtraField::ExtendedTimestamp(t) => t.mod_time(),
        _ => None,
    });
    let secs = match exact {
        Some(s) => u64::from(s),
        None => {
            let d = entry.last_modified()?;
            chrono::NaiveDate::from_ymd_opt(d.year().into(), d.month().into(), d.day().into())?
                .and_hms_opt(d.hour().into(), d.minute().into(), d.second().into())?
                .and_utc()
                .timestamp()
                .try_into()
                .ok()?
        }
    };
    Some(UNIX_EPOCH + Duration::from_secs(secs))
}

fn same(a: &Path, b: &Path) -> Result<bool> {
    if fs::metadata(a)?.len() != fs::metadata(b)?.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (BufReader::new(File::open(a)?), BufReader::new(File::open(b)?));
    loop {
        let (x, y) = (a.fill_buf()?, b.fill_buf()?);
        let n = x.len().min(y.len());
        if n == 0 {
            if x.len() != y.len() {
                bail!("file changed while comparing");
            }
            return Ok(true);
        }
        if x[..n] != y[..n] {
            return Ok(false);
        }
        a.consume(n);
        b.consume(n);
    }
}

#[cfg(test)]
mod tests;
