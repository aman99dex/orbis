//! The desktop app: one window, the commands in docs/rust-port-contract.md, and the watcher.
//!
//! Vault pages are hostile. Tauri treats every app-registered scheme (`vault` included) as
//! a "local" origin, and on Windows wry injects the IPC script and its key into sub-frames
//! too, where the page can read the key. What keeps them out:
//! - every vault file but PDF is CSP-sandboxed: opaque origin, which the IPC endpoint rejects;
//! - WebView2 delivers a frame's postMessage to the frame object, which nothing listens to
//!   (observed, not promised by wry: rerun tests/hostile.html after upgrading tauri or wry);
//! - the window never navigates away from the app, and `trusted` refuses anything that did.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use orbis_index::{Edge, GNode, PropRow, Query};
use orbis_mcp::memory::Memory;
use orbis_vault::{AgentChange, Card, Changed, Find, Found, Listed, Outcome, Pick, Properties, Reference, Renamed, Tag, Task, Vault};
use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Emitter, Manager, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::acp;
use crate::capture;
use crate::folders::{self, Folder, Saves};
use crate::terminal;

/// Largest text file the editor loads.
const MAX_TEXT: usize = 8 << 20;
/// Autosaves within this long of a snapshot don't take another.
const SNAPSHOT_EVERY: Duration = Duration::from_secs(600);

pub(crate) struct App {
    current: RwLock<Arc<Folder>>,
    mem: Option<Memory>,
    /// Where the remembered folders live.
    recents: PathBuf,
}

pub(crate) type Cmd<T> = std::result::Result<T, String>;

pub(crate) fn text<T>(r: Result<T>) -> Cmd<T> {
    r.map_err(|e| format!("{e:#}"))
}

impl App {
    /// The open folder. Each command takes it once and stays on it.
    pub(crate) fn folder(&self) -> Arc<Folder> {
        self.current.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The open folder, if the person has said programs may run for it. Everything that starts a
    /// program for the folder takes it from here.
    pub(crate) fn trusted(&self) -> Result<Arc<Folder>> {
        let f = self.folder();
        if !folders::is_trusted(&self.trust_file(), &f.ix.v.root) {
            bail!("this folder isn't trusted to run programs");
        }
        Ok(f)
    }

    pub(crate) fn trust_file(&self) -> PathBuf {
        self.recents.with_file_name("trusted.json")
    }
}

pub(crate) fn changed(handle: &AppHandle, paths: Vec<String>) {
    let _ = handle.emit("vault-changed", paths);
}

/// The file on disk has changed (or gone); a stale cache entry is healed by the watcher
/// or the next start.
pub(crate) fn reindex(f: &Folder, path: &str) {
    let here = f.ix.v.resolve(path).is_ok_and(|p| p.is_file());
    if let Err(e) = if here { f.ix.put(path) } else { f.ix.remove(path) } {
        eprintln!("orbis: index {path}: {e:#}");
    }
}

pub(crate) fn lock(saves: &Saves) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, (Instant, String)>> {
    saves.lock().unwrap_or_else(|e| e.into_inner())
}

/// The mark that Windows programs, old Notepad among them, put at the start of UTF-16 text.
pub(crate) fn is_utf16(raw: &[u8]) -> bool {
    raw.starts_with(&[0xff, 0xfe]) || raw.starts_with(&[0xfe, 0xff])
}

/// A file's content if it can be edited as text, or why not (`WHY` in frontend/src/lib/api.ts has the words).
/// Text that isn't UTF-8 stays closed: saving a lossy copy would corrupt it.
fn as_text(path: &str, raw: Vec<u8>) -> std::result::Result<String, &'static str> {
    if orbis_vault::is_binary_ext(orbis_vault::split_ext(path).1) {
        return Err("binary");
    }
    if is_utf16(&raw) {
        return Err("utf16");
    }
    let zeros = raw.contains(&0);
    match String::from_utf8(raw) {
        Err(_) if !zeros => Err("encoding"),
        Ok(text) if !zeros || orbis_vault::is_text(path) => if text.len() > MAX_TEXT { Err("big") } else { Ok(text) },
        _ => Err("binary"),
    }
}

/// Saves the editor buffer if the file is still what the editor started from.
fn save(v: &Vault, saves: &Saves, path: &str, content: &str, revision: &str) -> Result<String> {
    let mut written = lock(saves);
    let _files = v.lock()?;
    let old = match v.read_raw(path) {
        Ok(now) if orbis_vault::revision_of(&now) == revision => now,
        Ok(_) => bail!("CONFLICT: {path} changed on disk since it was opened"),
        Err(e) if e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) => {
            bail!("CONFLICT: {path} was moved or deleted since it was opened")
        }
        Err(e) => return Err(e),
    };
    let new = orbis_vault::revision_of(content.as_bytes());
    if new != revision {
        // `open_doc` gave no text for these, so whatever this is, it isn't an edit of the file.
        if as_text(path, old.clone()).is_err() {
            bail!("{path} can't be edited here; open it to see why");
        }
        // Saved once, it could never be opened or saved here again.
        if content.len() > MAX_TEXT {
            bail!("Can't save {path}: it would be over 8 MB, the most Orbis can edit. Take something out, or copy the text elsewhere");
        }
        // Bytes this app didn't write (an agent's, say) are always kept.
        let keep = written.get(path).filter(|(t, ours)| *ours == revision && t.elapsed() < SNAPSHOT_EVERY);
        let since = match keep {
            Some((t, _)) => *t,
            None => {
                v.snapshot(path)?;
                Instant::now()
            }
        };
        v.replace_raw(path, &old, content.as_bytes())?;
        written.insert(path.to_string(), (since, new.clone()));
    }
    Ok(new)
}

#[derive(Serialize)]
struct Doc {
    card: Card,
    content: String,
    text: bool,
    why: Option<&'static str>,
    size: u64,
    revision: String,
    props: Properties,
}

#[derive(Serialize)]
struct Hood {
    cards: Vec<Card>,
    edges: Vec<Edge>,
}

#[derive(Serialize)]
struct Graph {
    nodes: Vec<GNode>,
    edges: Vec<Edge>,
}

#[tauri::command(async)]
fn root(app: State<App>) -> String {
    app.folder().ix.v.root.to_string_lossy().into_owned()
}

#[tauri::command(async)]
fn cards(app: State<App>) -> Cmd<Vec<Card>> {
    text(app.folder().ix.all())
}

#[tauri::command(async)]
fn search(app: State<App>, q: String) -> Cmd<Vec<Card>> {
    text(app.folder().ix.search(&Query { text: q, limit: 50, ..Default::default() }))
}

fn doc(v: &Vault, path: &str) -> Result<Doc> {
    let (card, _, props) = v.read_all(path)?;
    let raw = v.read_raw(path)?;
    let revision = orbis_vault::revision_of(&raw);
    let size = raw.len() as u64;
    let content = as_text(path, raw);
    Ok(Doc { card, text: content.is_ok(), why: content.as_ref().err().copied(), content: content.unwrap_or_default(), size, revision, props })
}

#[tauri::command(async)]
fn open_doc(app: State<App>, path: String) -> Cmd<Doc> {
    text(doc(&app.folder().ix.v, &path))
}

#[tauri::command(async)]
fn save_content(app: State<App>, path: String, content: String, revision: String) -> Cmd<String> {
    let f = app.folder();
    let new = text(save(&f.ix.v, &f.saves, &path, &content, &revision))?;
    reindex(&f, &path);
    Ok(new)
}

#[tauri::command(async)]
fn save_card(app: State<App>, card: Card) -> Cmd<String> {
    let f = app.folder();
    let mut written = lock(&f.saves);
    let _files = text(f.ix.v.lock())?;
    let path = card.path.clone();
    written.remove(&path);
    text(f.ix.v.save_card(card))?;
    reindex(&f, &path);
    text(f.ix.v.revision(&path))
}

fn new_file(v: &Vault, kind: &str, title: &str, folder: Option<&str>) -> Result<String> {
    if (orbis_vault::dir_for(kind).is_none() && kind != "drawing") || matches!(kind, "pdf" | "image") {
        return Err(anyhow!("can't create {kind:?} here; use Import for PDFs and images"));
    }
    let ext = orbis_vault::default_ext(kind);
    let untitled = title.trim().is_empty();
    let title = if untitled { "Untitled" } else { title.trim() }.to_string();
    let path = v.new_path(kind, folder, &format!("{}{ext}", orbis_vault::slug(&title)));
    let body = if ext == ".excalidraw" {
        r##"{"type":"excalidraw","version":2,"source":"orbis","elements":[],"appState":{"viewBackgroundColor":"#ffffff"},"files":{}}"##.to_string()
    } else if ext == ".html" {
        let t = title.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        format!("<!doctype html>\n<html>\n<head><meta charset=\"utf-8\"><title>{t}</title></head>\n<body>\n<h1>{t}</h1>\n</body>\n</html>\n")
    } else {
        format!("# {title}\n\n")
    };
    // No card yet, so the title follows what the person writes.
    if untitled {
        v.write_new(&path, if ext == ".md" { "# " } else { &body }.as_bytes())?;
        return Ok(path);
    }
    let card = Card { path, title, created_by: "human".into(), ..Default::default() };
    Ok(v.write(card, body.as_bytes())?.path)
}

#[tauri::command(async)]
fn create(handle: AppHandle, app: State<App>, kind: String, title: String, folder: Option<String>) -> Cmd<String> {
    let f = app.folder();
    let _guard = (lock(&f.saves), text(f.ix.v.lock())?);
    let path = text(new_file(&f.ix.v, &kind, &title, folder.as_deref()))?;
    reindex(&f, &path);
    changed(&handle, vec![path.clone()]);
    Ok(path)
}

/// A picture of a drawing, saved next to it under a free name.
#[tauri::command(async)]
fn save_export(handle: AppHandle, app: State<App>, path: String, ext: String, data: Vec<u8>) -> Cmd<String> {
    let f = app.folder();
    let _guard = (lock(&f.saves), text(f.ix.v.lock())?);
    let to = text(export_file(&f.ix.v, &path, &ext, &data))?;
    reindex(&f, &to);
    changed(&handle, vec![to.clone()]);
    Ok(to)
}

fn export_file(v: &Vault, path: &str, ext: &str, data: &[u8]) -> Result<String> {
    if !matches!(ext, "png" | "svg") {
        return Err(anyhow!("can only export png or svg"));
    }
    let to = v.free_path(&format!("{}.{ext}", orbis_vault::split_ext(path).0));
    v.write_new(&to, data)?;
    Ok(to)
}

/// The largest image a paste or drop may add.
const MAX_IMAGE: usize = 20 << 20;

/// The extension an image's own first bytes call for. SVG is left out: it can carry script.
fn image_ext(data: &[u8]) -> Option<&'static str> {
    match data {
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f' | b's', ..] => Some("avif"),
        [b'B', b'M', ..] => Some("bmp"),
        _ => None,
    }
}

fn new_image(v: &Vault, data: &[u8]) -> Result<String> {
    if data.len() > MAX_IMAGE {
        bail!("that image is over 20 MB, too large to add");
    }
    let ext = image_ext(data).context("that isn't a PNG, JPEG, GIF, WebP, AVIF or BMP image")?;
    let name = format!("pasted-{}.{ext}", chrono::Local::now().format("%Y-%m-%d-%H%M%S"));
    let path = v.new_path("image", Some("images"), &name);
    v.write_new(&path, data)?;
    Ok(path)
}

/// Saves a pasted or dropped image. The bytes are the whole request body.
#[tauri::command(async)]
fn save_image(handle: AppHandle, app: State<App>, request: tauri::ipc::Request<'_>) -> Cmd<String> {
    let data = match request.body() {
        tauri::ipc::InvokeBody::Raw(d) => std::borrow::Cow::Borrowed(d.as_slice()),
        // Where the raw channel is unavailable Tauri sends the bytes as a JSON array.
        tauri::ipc::InvokeBody::Json(j) => std::borrow::Cow::Owned(text(serde_json::from_value::<Vec<u8>>(j.clone()).context("no image bytes"))?),
    };
    let f = app.folder();
    let _guard = (lock(&f.saves), text(f.ix.v.lock())?);
    let path = text(new_image(&f.ix.v, &data))?;
    reindex(&f, &path);
    changed(&handle, vec![path.clone()]);
    Ok(path)
}

#[tauri::command(async)]
fn trash(handle: AppHandle, window: WebviewWindow, app: State<App>, path: String) -> Cmd<bool> {
    let f = app.folder();
    let yes = handle
        .dialog()
        .message(format!("Move {path} to the recycle bin?"))
        .title("Delete file")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Delete".into(), "Cancel".into()))
        .parent(&window)
        .blocking_show();
    if !yes {
        return Ok(false);
    }
    let _guard = (lock(&f.saves), text(f.ix.v.lock())?);
    text(f.ix.v.trash(&path))?;
    reindex(&f, &path);
    Ok(true)
}

/// Copies files in. Folders are skipped, and named in the error after the rest are in.
fn import_all(f: &Folder, sources: &[PathBuf]) -> (Vec<String>, Cmd<()>) {
    let (mut added, mut skipped) = (Vec::new(), Vec::new());
    let _saves = lock(&f.saves); // always before the folder's lock, or an autosave and this wait on each other
    let _files = match f.ix.v.lock() {
        Ok(l) => l,
        Err(e) => return (added, Err(format!("{e:#}"))),
    };
    for src in sources {
        if !src.is_absolute() || !src.is_file() {
            skipped.push(src.display().to_string());
            continue;
        }
        match f.ix.v.import(src, Card::default()) {
            Ok(card) => {
                reindex(f, &card.path);
                added.push(card.path);
            }
            Err(e) => return (added, Err(format!("{e:#}"))),
        }
    }
    let status = if skipped.is_empty() {
        Ok(())
    } else {
        Err(format!("Only files can be added, not folders. Added {}; skipped: {}", added.len(), skipped.join(", ")))
    };
    (added, status)
}

fn import_and_tell(handle: &AppHandle, f: &Folder, sources: &[PathBuf]) -> Cmd<Vec<String>> {
    let (added, status) = import_all(f, sources);
    if !added.is_empty() {
        changed(handle, added.clone());
    }
    status.map(|()| added)
}

#[tauri::command(async)]
fn import_files(handle: AppHandle, window: WebviewWindow, app: State<App>) -> Cmd<Vec<String>> {
    let f = app.folder();
    let picked = handle.dialog().file().set_title("Add files to Orbis").set_parent(&window).blocking_pick_files();
    let sources: Cmd<Vec<PathBuf>> =
        picked.unwrap_or_default().into_iter().map(|p| text(p.into_path().context("not a local file"))).collect();
    import_and_tell(&handle, &f, &sources?)
}

#[tauri::command(async)]
fn import_paths(handle: AppHandle, app: State<App>, paths: Vec<String>) -> Cmd<Vec<String>> {
    let sources: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    import_and_tell(&handle, &app.folder(), &sources)
}

#[tauri::command(async)]
fn neighbors(app: State<App>, path: String, depth: usize) -> Cmd<Hood> {
    text(app.folder().ix.neighbors(&path, depth).map(|(cards, edges)| Hood { cards, edges }))
}

#[tauri::command(async)]
fn graph(app: State<App>) -> Cmd<Graph> {
    text(app.folder().ix.graph().map(|(nodes, edges)| Graph { nodes, edges }))
}

#[tauri::command(async)]
fn history(app: State<App>, path: String) -> Cmd<Vec<String>> {
    text(app.folder().ix.v.history(&path))
}

#[tauri::command(async)]
fn version_content(app: State<App>, path: String, id: String) -> Cmd<String> {
    text(app.folder().ix.v.version(&path, &id)).map(|raw| String::from_utf8_lossy(&raw).into_owned())
}

#[tauri::command(async)]
fn restore(app: State<App>, path: String, id: String) -> Cmd<()> {
    let f = app.folder();
    let mut written = lock(&f.saves);
    let _files = text(f.ix.v.lock())?;
    written.remove(&path);
    text(f.ix.v.restore(&path, &id))?;
    reindex(&f, &path);
    Ok(())
}

#[tauri::command(async)]
fn folders(app: State<App>) -> Cmd<Vec<String>> {
    text(app.folder().ix.v.folders())
}

#[tauri::command(async)]
fn create_folder(handle: AppHandle, app: State<App>, path: String) -> Cmd<()> {
    text(app.folder().ix.v.create_folder(&path))?;
    changed(&handle, vec![path]);
    Ok(())
}

#[derive(Serialize)]
struct Moved {
    path: String,
    updated: Vec<String>,
    failed: Vec<String>,
    left: Vec<String>,
}

/// Renames and keeps the links to the file working.
#[tauri::command(async)]
fn rename(handle: AppHandle, app: State<App>, path: String, to: String) -> Cmd<Moved> {
    let f = app.folder();
    let mut written = lock(&f.saves);
    let _files = text(f.ix.v.lock())?;
    let Renamed { path: new, updated, failed, left } = text(f.ix.v.rename_linked(&path, &to))?;
    let mut paths = vec![path, new.clone()];
    paths.extend(updated.iter().filter(|p| **p != new).cloned());
    for p in &paths {
        written.remove(p);
        reindex(&f, p);
    }
    changed(&handle, paths);
    Ok(Moved { path: new, updated, failed, left })
}

#[tauri::command(async)]
fn rename_folder(handle: AppHandle, app: State<App>, path: String, to: String) -> Cmd<Moved> {
    let f = app.folder();
    let mut written = lock(&f.saves);
    let _files = text(f.ix.v.lock())?;
    let (Renamed { path: new, updated, failed, left }, moves) = text(f.ix.v.rename_folder(&path, &to))?;
    let mut paths: Vec<String> = moves.into_iter().flat_map(|(a, b)| [a, b]).collect();
    paths.extend(updated.iter().cloned());
    paths.sort();
    paths.dedup();
    for p in &paths {
        written.remove(p);
        reindex(&f, p);
    }
    changed(&handle, vec![]);
    Ok(Moved { path: new, updated, failed, left })
}

#[tauri::command(async)]
fn trash_folder(handle: AppHandle, window: WebviewWindow, app: State<App>, path: String) -> Cmd<bool> {
    let f = app.folder();
    let yes = handle
        .dialog()
        .message(format!("Move the folder {path} and everything in it to the recycle bin?"))
        .title("Delete folder")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Delete".into(), "Cancel".into()))
        .parent(&window)
        .blocking_show();
    if !yes {
        return Ok(false);
    }
    let _guard = (lock(&f.saves), text(f.ix.v.lock())?);
    for p in text(f.ix.v.trash_folder(&path))? {
        reindex(&f, &p);
    }
    changed(&handle, vec![]);
    Ok(true)
}

#[tauri::command(async)]
fn rows(app: State<App>, folder: String) -> Cmd<Vec<PropRow>> {
    text(app.folder().ix.rows(&folder))
}

#[tauri::command(async)]
fn set_property(handle: AppHandle, app: State<App>, path: String, key: String, value: Option<serde_json::Value>) -> Cmd<()> {
    let f = app.folder();
    let mut written = lock(&f.saves);
    let _files = text(f.ix.v.lock())?;
    if text(f.ix.v.set_property(&path, &key, value.as_ref()))? {
        written.remove(&path);
        reindex(&f, &path);
        changed(&handle, vec![path]);
    }
    Ok(())
}

#[derive(Serialize)]
struct References {
    linked: Vec<Reference>,
    mentions: Vec<Reference>,
}

#[tauri::command(async)]
fn references(app: State<App>, path: String) -> Cmd<References> {
    text(app.folder().ix.references(&path).map(|(linked, mentions)| References { linked, mentions }))
}

#[tauri::command(async)]
fn find(app: State<App>, query: Find, with: String) -> Cmd<Found> {
    text(app.folder().ix.find(&query, &with))
}

/// One write across many files, under the locks; what changed is reindexed and announced.
fn across(handle: &AppHandle, app: &App, write: impl FnOnce(&Vault) -> Result<Outcome>) -> Cmd<Outcome> {
    let f = app.folder();
    let mut written = lock(&f.saves);
    let _files = text(f.ix.v.lock())?;
    let out = text(write(&f.ix.v))?;
    let paths: Vec<String> = out.changed.iter().map(|c| c.path.clone()).collect();
    for p in &paths {
        written.remove(p);
        reindex(&f, p);
    }
    if !paths.is_empty() {
        changed(handle, paths);
    }
    Ok(out)
}

#[tauri::command(async)]
fn replace(handle: AppHandle, app: State<App>, query: Find, with: String, picks: Vec<Pick>) -> Cmd<Outcome> {
    across(&handle, &app, |v| v.replace(&query, &with, &picks))
}

#[tauri::command(async)]
fn undo_rewrite(handle: AppHandle, app: State<App>, files: Vec<Changed>) -> Cmd<Outcome> {
    across(&handle, &app, |v| Ok(v.undo_rewrite(&files)))
}

#[tauri::command(async)]
fn tags(app: State<App>) -> Cmd<Listed<Tag>> {
    text(app.folder().ix.v.tags())
}

#[tauri::command(async)]
fn retag(handle: AppHandle, app: State<App>, from: String, to: Option<String>) -> Cmd<Outcome> {
    across(&handle, &app, |v| v.retag(&from, to.as_deref()))
}

#[tauri::command(async)]
fn tasks(app: State<App>) -> Cmd<Listed<Task>> {
    text(app.folder().ix.v.tasks())
}

fn tick_task(v: &Vault, saves: &Saves, path: &str, line: usize, expected: &str, done: bool) -> Result<()> {
    let raw = v.read_raw(path)?;
    let old = std::str::from_utf8(&raw).context("not UTF-8 text")?;
    let new = orbis_vault::toggle_task(old, line, expected, done).context("CONFLICT: that line changed; the list has been refreshed")?;
    save(v, saves, path, &new, &orbis_vault::revision_of(&raw))?;
    Ok(())
}

#[tauri::command(async)]
fn set_task(handle: AppHandle, app: State<App>, path: String, line: usize, expected: String, done: bool) -> Cmd<()> {
    let f = app.folder();
    text(tick_task(&f.ix.v, &f.saves, &path, line, &expected, done))?;
    reindex(&f, &path);
    changed(&handle, vec![path]);
    Ok(())
}

/// A new note or view file with this content; one that is already there is left alone.
fn new_text(v: &Vault, path: &str, content: &str) -> Result<bool> {
    if orbis_vault::is_binary_ext(orbis_vault::split_ext(path).1) {
        bail!("{path} is not a kind of file that holds text");
    }
    if v.resolve(path)?.exists() {
        return Ok(false);
    }
    v.write_new(path, content.as_bytes())?;
    Ok(true)
}

#[tauri::command(async)]
fn create_text(handle: AppHandle, app: State<App>, path: String, content: String) -> Cmd<()> {
    let f = app.folder();
    let _guard = (lock(&f.saves), text(f.ix.v.lock())?);
    if text(new_text(&f.ix.v, &path, &content))? {
        reindex(&f, &path);
        changed(&handle, vec![path]);
    }
    Ok(())
}

#[tauri::command(async)]
fn set_block_external(on: bool) {
    crate::files::block_external(on);
}

#[tauri::command(async)]
fn set_title(app: State<App>, path: String, title: String) -> Cmd<()> {
    let f = app.folder();
    let mut written = lock(&f.saves);
    let _files = text(f.ix.v.lock())?;
    written.remove(&path);
    text(f.ix.v.set_title(&path, &title))?;
    reindex(&f, &path);
    Ok(())
}

#[tauri::command(async)]
fn agent_changes(app: State<App>) -> Vec<AgentChange> {
    app.folder().ix.v.agent_changes()
}

#[tauri::command(async)]
fn keep_change(handle: AppHandle, app: State<App>, path: String) -> Cmd<()> {
    let f = app.folder();
    let _guard = (lock(&f.saves), text(f.ix.v.lock())?);
    text(f.ix.v.keep_change(&path))?;
    reindex(&f, &path);
    changed(&handle, vec![path]);
    Ok(())
}

#[tauri::command(async)]
fn undo_change(handle: AppHandle, app: State<App>, path: String) -> Cmd<bool> {
    let f = app.folder();
    let mut written = lock(&f.saves);
    let _files = text(f.ix.v.lock())?;
    written.remove(&path);
    let kept = text(f.ix.v.undo_change(&path))?;
    reindex(&f, &path);
    changed(&handle, vec![path]);
    Ok(kept)
}

#[derive(Serialize)]
struct Place {
    path: String,
    name: String,
}

#[derive(Serialize)]
struct FolderInfo {
    root: String,
    name: String,
    recent: Vec<Place>,
}

fn place(dir: &Path) -> Place {
    let path = dir.to_string_lossy().into_owned();
    let name = dir.file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
    Place { path, name }
}

#[tauri::command(async)]
fn folder_info(app: State<App>) -> FolderInfo {
    let f = app.folder();
    let open = place(&f.ix.v.root);
    let recent = folders::load(&app.recents).iter().filter(|p| **p != f.ix.v.root && p.is_dir()).map(|p| place(p)).collect();
    FolderInfo { root: open.path, name: open.name, recent }
}

/// The page may only name a folder it was shown; any other comes from the native picker.
fn recent(file: &Path, path: &str) -> Cmd<PathBuf> {
    let known = folders::load(file).into_iter().find(|p| p.to_string_lossy() == path);
    known.ok_or_else(|| "that folder isn't one of the recent ones".into())
}

#[tauri::command(async)]
fn open_folder(handle: AppHandle, window: WebviewWindow, app: State<App>, path: Option<String>) -> Cmd<Option<String>> {
    let dir = match path {
        Some(p) => recent(&app.recents, &p)?,
        None => {
            let picked = handle.dialog().file().set_title("Open a folder").set_parent(&window).blocking_pick_folder();
            let Some(picked) = picked else { return Ok(None) };
            text(picked.into_path().context("not a local folder"))?
        }
    };
    let home = handle.path().home_dir().map_err(|e| e.to_string())?;
    text(folders::check(&dir, &home))?;
    let dir = std::path::absolute(&dir).map_err(|e| e.to_string())?;
    let name = dir.to_string_lossy().into_owned();
    if dir != app.folder().ix.v.root {
        let next = Arc::new(text(open(&handle, &dir))?);
        let old = std::mem::replace(&mut *app.current.write().unwrap_or_else(|e| e.into_inner()), next.clone());
        old.stop_watching();
        sync_behind(&handle, next);
    }
    handle.state::<terminal::Terminals>().close_all(); // the page starts over, and so does its panel
    handle.state::<crate::lsp::Servers>().close_all();
    handle.state::<acp::Agent>().close();
    handle.state::<crate::project::Preview>().close();
    if let Err(e) = folders::remember(&app.recents, &dir) {
        eprintln!("orbis: {e:#}");
    }
    Ok(Some(name))
}

/// Opens the item's folder in the file manager with it selected; the root opens itself.
fn revealable(v: &Vault, path: &str) -> Result<PathBuf> {
    let abs = v.resolve(path)?;
    // A link inside the folder must not lead the file manager outside it.
    let real = std::fs::canonicalize(&abs).with_context(|| format!("no such item: {path}"))?;
    if !real.starts_with(std::fs::canonicalize(&v.root)?) {
        bail!("{path} points outside this folder");
    }
    Ok(abs)
}

#[tauri::command(async)]
fn reveal(app: State<App>, path: Option<String>) -> Cmd<()> {
    let f = app.folder();
    match path {
        Some(p) => tauri_plugin_opener::reveal_item_in_dir(text(revealable(&f.ix.v, &p))?),
        None => tauri_plugin_opener::open_path(&f.ix.v.root, None::<&str>),
    }
    .map_err(|e| e.to_string())
}

fn is_web(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

#[tauri::command(async)]
fn open_external(url: String) -> Cmd<()> {
    if !is_web(&url) {
        return Err("only http and https links can be opened".into());
    }
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// The one-liner that connects Claude Code to this Orbis.
#[tauri::command(async)]
fn agent_command(app: State<App>) -> String {
    let exe = crate::agents::own_exe();
    let root = app.folder().ix.v.root.clone();
    format!(r#"claude mcp add orbis --scope user -- "{}" mcp -root "{}""#, exe.display(), root.display())
}

#[tauri::command(async)]
fn export_zip(handle: AppHandle, window: WebviewWindow, app: State<App>) -> Cmd<String> {
    let f = app.folder();
    let name = format!("orbis-{}.zip", chrono::Local::now().format("%Y-%m-%d"));
    let picked = handle
        .dialog()
        .file()
        .set_title("Export Orbis")
        .set_file_name(name)
        .add_filter("Zip archive", &["zip"])
        .set_parent(&window)
        .blocking_save_file();
    let Some(file) = picked else { return Ok(String::new()) };
    let mut dest = text(file.into_path().context("not a local file"))?;
    if !dest.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        dest.as_mut_os_string().push(".zip");
    }
    text(orbis_portable::export(&f.ix.v, &dest))?;
    Ok(dest.to_string_lossy().into_owned())
}

#[tauri::command(async)]
fn import_zip(handle: AppHandle, window: WebviewWindow, app: State<App>) -> Cmd<Option<orbis_portable::Imported>> {
    let f = app.folder();
    let picked = handle
        .dialog()
        .file()
        .set_title("Import an Orbis zip")
        .add_filter("Zip archive", &["zip"])
        .set_parent(&window)
        .blocking_pick_file();
    let Some(file) = picked else { return Ok(None) };
    let src = text(file.into_path().context("not a local file"))?;
    let res = {
        let _guard = (lock(&f.saves), text(f.ix.v.lock())?);
        text(orbis_portable::import(&f.ix.v, &src))?
    };
    text(f.ix.sync())?;
    changed(&handle, Vec::new());
    Ok(Some(res))
}

/// What `bring_preview` was last shown; the page never names a path itself.
static PICKED: std::sync::Mutex<Option<orbis_portable::Source>> = std::sync::Mutex::new(None);

/// Picks a Notion export (kind "notion") or a folder of notes, and says what importing it would do.
#[tauri::command(async)]
fn bring_preview(handle: AppHandle, window: WebviewWindow, app: State<App>, kind: String) -> Cmd<Option<orbis_portable::Brought>> {
    let dialog = handle.dialog().file().set_parent(&window);
    let picked = if kind == "notion" {
        dialog.set_title("Choose the zip Notion gave you").add_filter("Zip archive", &["zip"]).blocking_pick_file()
    } else {
        dialog.set_title("Choose a folder of notes").blocking_pick_folder()
    };
    let Some(picked) = picked else { return Ok(None) };
    let path = text(picked.into_path().context("not on this computer"))?;
    let source = if kind == "notion" { orbis_portable::Source::Notion(path) } else { orbis_portable::Source::Folder(path) };
    let found = text(orbis_portable::preview(&app.folder().ix.v, &source))?;
    *PICKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(source);
    Ok(Some(found))
}

#[tauri::command(async)]
fn bring_import(handle: AppHandle, app: State<App>) -> Cmd<orbis_portable::Brought> {
    let f = app.folder();
    let source = PICKED.lock().unwrap_or_else(|e| e.into_inner()).take().ok_or("choose what to import first")?;
    let res = {
        let _guard = (lock(&f.saves), text(f.ix.v.lock())?);
        text(orbis_portable::bring(&f.ix.v, &source))?
    };
    text(f.ix.sync())?;
    changed(&handle, Vec::new());
    Ok(res)
}

#[tauri::command(async)]
fn memory_mode(app: State<App>) -> &'static str {
    app.mem.as_ref().map_or("", Memory::mode)
}

fn memory<'a>(app: &'a State<App>) -> Cmd<&'a Memory> {
    app.mem.as_ref().ok_or_else(|| "Agentic Memory isn't set up".into())
}

#[tauri::command(async)]
fn memory_context(app: State<App>) -> Cmd<String> {
    text(memory(&app)?.context(""))
}

#[tauri::command(async)]
fn recall(app: State<App>, q: String) -> Cmd<String> {
    text(memory(&app)?.recall(&q, "", 0, false))
}

#[tauri::command(async)]
fn set_fullscreen(window: WebviewWindow, on: bool) -> Cmd<()> {
    window.set_fullscreen(on).map_err(|e| e.to_string())
}

/// Where the main window was before it moved to another screen for a talk.
static BEFORE_TALK: std::sync::Mutex<Option<tauri::PhysicalPosition<i32>>> = std::sync::Mutex::new(None);

/// Where the presenter view goes on its screen, in the logical pixels a window is made with. At
/// 200% a 1920x1080 screen has only 960x540 of them, less than the window would like.
fn presenter_place(work: &tauri::PhysicalRect<i32, u32>, scale: f64) -> (tauri::LogicalPosition<f64>, tauri::LogicalSize<f64>) {
    let at = work.position.to_logical::<f64>(scale);
    let room = work.size.to_logical::<f64>(scale);
    // 40 on each side, and the title bar.
    (tauri::LogicalPosition::new(at.x + 40.0, at.y + 40.0), tauri::LogicalSize::new((room.width - 80.0).min(1100.0), (room.height - 112.0).min(720.0)))
}

/// Opens or closes the presenter view, a second window that shows only app content: it gets no
/// permissions (capabilities/presenter.json) and no vault files. With a second screen the main
/// window moves there for the audience. False means nothing was opened: one screen, not `anyway`.
#[tauri::command(async)]
fn presenter(handle: AppHandle, window: WebviewWindow, open: bool, anyway: bool) -> Cmd<bool> {
    let fail = |e: tauri::Error| e.to_string();
    let existing = handle.get_webview_window("presenter");
    let mut before = BEFORE_TALK.lock().unwrap_or_else(|e| e.into_inner());
    if !open {
        if let Some(p) = existing {
            p.destroy().map_err(fail)?;
        }
        if let Some(at) = before.take() {
            window.set_fullscreen(false).map_err(fail)?;
            window.set_position(at).map_err(fail)?;
        }
        return Ok(false);
    }
    if let Some(p) = existing {
        p.set_focus().map_err(fail)?;
        return Ok(true);
    }
    let here = window.current_monitor().map_err(fail)?;
    let other = window
        .available_monitors()
        .map_err(fail)?
        .into_iter()
        .find(|m| here.as_ref().is_some_and(|h| h.position() != m.position()));
    if other.is_none() && !anyway {
        return Ok(false);
    }
    let mut view = WebviewWindowBuilder::new(&handle, "presenter", WebviewUrl::App("index.html".into()))
        .title("Orbis presenter")
        .inner_size(1100.0, 720.0)
        .min_inner_size(640.0, 420.0)
        .background_color(tauri::window::Color(23, 18, 43, 255))
        .on_navigation(may_navigate)
        .on_new_window(|_, _| NewWindowResponse::Deny);
    if let Some(h) = &here {
        let (at, size) = presenter_place(h.work_area(), h.scale_factor());
        view = view.position(at.x, at.y).inner_size(size.width, size.height);
    }
    let view = view.build().map_err(fail)?;
    if let Some(m) = other {
        if before.is_none() {
            window.set_fullscreen(false).map_err(fail)?;
            *before = Some(window.outer_position().map_err(fail)?);
        }
        window.set_position(*m.position()).map_err(fail)?;
        window.set_fullscreen(true).map_err(fail)?;
    }
    view.set_focus().map_err(fail)?;
    Ok(true)
}

/// Saves an exported page where the person says; the page never chooses the path.
#[tauri::command(async)]
fn export_html(handle: AppHandle, window: WebviewWindow, name: String, html: String) -> Cmd<String> {
    let picked = handle
        .dialog()
        .file()
        .set_title("Export as HTML")
        .set_file_name(name)
        .add_filter("Web page", &["html"])
        .set_parent(&window)
        .blocking_save_file();
    let Some(file) = picked else { return Ok(String::new()) };
    let mut dest = text(file.into_path().context("not a local file"))?;
    if !dest.extension().is_some_and(|e| e.eq_ignore_ascii_case("html")) {
        dest.as_mut_os_string().push(".html");
    }
    std::fs::write(&dest, html).map_err(|e| e.to_string())?;
    Ok(dest.to_string_lossy().into_owned())
}

/// Where the app's own pages live.
fn app_origin() -> &'static str {
    if tauri::is_dev() {
        "http://localhost:5173"
    } else if cfg!(windows) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    }
}

pub(crate) fn is_app_url(url: &Url) -> bool {
    Url::parse(app_origin()).is_ok_and(|app| {
        url.scheme() == app.scheme() && url.host_str() == app.host_str() && url.port() == app.port()
    })
}

/// What the main window may navigate to. Windows reports only top-level navigations here.
/// WebKit reports frames too and can't be told apart, so the vault frame and the preview of a
/// local site have to pass; if the window itself ever lands on one, `trusted` refuses its commands.
fn may_navigate(url: &Url) -> bool {
    is_app_url(url) || (cfg!(not(windows)) && (matches!(url.scheme(), "vault" | "about" | "blob") || is_local_site(url)))
}

/// A site the preview may show: served by this computer, under its own names only.
pub(crate) fn is_local_site(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
        && url.username().is_empty()
        && url.password().is_none()
}

/// True if the window is showing the app and the request (when it says) came from it.
fn trusted<R: tauri::Runtime>(message: &tauri::ipc::InvokeMessage<R>) -> bool {
    let origin_ok = match message.headers().get("origin") {
        None => true,
        Some(o) => o.to_str().ok().and_then(|o| Url::parse(o).ok()).is_some_and(|o| is_app_url(&o)),
    };
    origin_ok && message.webview_ref().url().is_ok_and(|u| is_app_url(&u))
}

/// macOS's stock Quit ends the process without asking the window, losing unsaved text.
/// This menu's Quit closes the window instead, so the page can flush first.
fn mac_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let sep = PredefinedMenuItem::separator;
    Menu::with_items(app, &[
        &Submenu::with_items(app, "Orbis", true, &[
            &PredefinedMenuItem::about(app, None, None)?,
            &sep(app)?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &sep(app)?,
            &MenuItem::with_id(app, "quit", "Quit Orbis", true, Some("CmdOrCtrl+Q"))?,
        ])?,
        &Submenu::with_items(app, "Edit", true, &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &sep(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ])?,
        &Submenu::with_items(app, "Window", true, &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::fullscreen(app, None)?,
            &PredefinedMenuItem::close_window(app, None)?,
        ])?,
    ])
}

fn open(handle: &AppHandle, root: &Path) -> Result<Folder> {
    let events = handle.clone();
    Folder::open(root, move |paths| changed(&events, paths))
}

/// Indexing carries on behind the window.
fn sync_behind(handle: &AppHandle, f: Arc<Folder>) {
    let handle = handle.clone();
    std::thread::spawn(move || {
        if let Err(e) = f.ix.catch_up(|| changed(&handle, Vec::new())) {
            eprintln!("orbis: initial sync: {e:#}");
        }
        changed(&handle, Vec::new());
    });
}

/// Opens the folder, then the window. `flag` is -root.
fn start(handle: &AppHandle, flag: Option<PathBuf>) -> Result<()> {
    let recents = handle.path().app_config_dir()?.join("folders.json");
    let env = std::env::var_os("ORBIS_ROOT").filter(|r| !r.is_empty()).map(PathBuf::from);
    let asked = flag.is_some() || env.is_some();
    let default = crate::default_root();
    let root = folders::start_root(flag, env, folders::load(&recents).into_iter().next(), default.clone());
    let folder = match open(handle, &root) {
        Ok(f) => f,
        // A remembered folder that stopped working must not keep the app from starting.
        Err(e) if !asked && root != default => {
            eprintln!("orbis: {}: {e:#}", root.display());
            open(handle, &default)?
        }
        Err(e) => return Err(e),
    };
    let folder = Arc::new(folder);
    if let Err(e) = folders::remember(&recents, &folder.ix.v.root) {
        eprintln!("orbis: {e:#}");
    }
    handle.manage(terminal::Terminals::default());
    handle.manage(crate::lsp::Servers::default());
    handle.manage(acp::Agent::default());
    handle.manage(crate::project::Preview::default());
    handle.manage(App { current: RwLock::new(folder.clone()), mem: Memory::from_env(), recents });

    let window = WebviewWindowBuilder::new(handle, "main", WebviewUrl::App("index.html".into()))
        .title("Orbis")
        .inner_size(1320.0, 840.0)
        .min_inner_size(720.0, 480.0)
        // Scaled up, a small screen has less room than that: 1536x816 at 125%, 960x492 at 200%.
        // The margin is the invisible edge Windows gives a window without a frame.
        .prevent_overflow_with_margin(tauri::LogicalSize::new(16.0, 9.0))
        .center()
        .background_color(tauri::window::Color(23, 18, 43, 255))
        .on_navigation(may_navigate)
        .on_new_window(|_, _| NewWindowResponse::Deny);
    // The page draws its own title bar on Windows and macOS. Dropped files arrive as
    // Tauri drag-drop events, which give the paths `import_paths` takes.
    #[cfg(windows)]
    let window = window.decorations(false).shadow(true);
    #[cfg(target_os = "macos")]
    let window = window.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    capture::init(handle); // before the page can ask for a shortcut
    crate::update::init(handle);
    let main = window.build()?;
    // The other windows are no use alone and must not keep the app running.
    let others = handle.clone();
    main.on_window_event(move |e| {
        if matches!(e, tauri::WindowEvent::Destroyed) {
            capture::capture_close(others.clone());
            others.state::<terminal::Terminals>().close_all();
            others.state::<crate::lsp::Servers>().close_all();
            others.state::<acp::Agent>().close();
            if let Some(p) = others.get_webview_window("presenter") {
                let _ = p.destroy();
            }
        }
    });

    sync_behind(handle, folder);
    Ok(())
}

fn commands() -> impl Fn(tauri::ipc::Invoke) -> bool {
    tauri::generate_handler![
        folder_info, open_folder, reveal, folders, set_title, create_folder, rename, rename_folder, trash_folder, import_paths, version_content, agent_changes,
        keep_change, undo_change,
        root, cards, search, open_doc, save_content, save_image, save_card, create, trash, import_files, neighbors,
        graph, history, restore, open_external, agent_command, export_zip, import_zip, memory_mode, memory_context,
        recall, set_fullscreen, rows, set_property, references, create_text, set_block_external, bring_preview, bring_import, presenter, export_html, capture::set_capture_shortcut, capture::capture_append, capture::capture_close, find, replace, undo_rewrite, tags, retag, tasks, set_task, save_export,
        terminal::terminal_setup, terminal::terminal_open, terminal::terminal_write, terminal::terminal_drawn, terminal::terminal_resize, terminal::terminal_close, terminal::terminal_busy,
        terminal::terminal_run, crate::programs::programs, crate::programs::trusted, crate::programs::trust_folder,
        // run code (run.rs)
        crate::run::run_commands, crate::run::set_run_command, crate::run::run_snippet,
        // agents (agents.rs)
        crate::agents::agent_words,

        // git (git.rs)
        crate::git::git_here, crate::git::git_state, crate::git::git_compare, crate::git::git_commit, crate::git::git_switch, crate::git::git_init, crate::git::git_stop,

        // code help (lsp.rs)
        crate::lsp::lsp_start, crate::lsp::lsp_send, crate::lsp::lsp_stop,

        // agent panel (acp.rs)
        acp::acp_need, acp::acp_start, acp::acp_prompt, acp::acp_answer, acp::acp_stop, acp::acp_always,

        // updates (update.rs)
        crate::update::update_offered, crate::update::update_check, crate::update::update_download, crate::update::update_others, crate::update::update_install,

        // project scripts (project.rs)
        crate::project::project_scripts, crate::project::preview_open,
    ]
}

pub fn run(root: Option<PathBuf>) -> tauri::Result<()> {
    // Windows looks for a DLL in the folder a program was started from, and opening a terminal asks for
    // one Windows itself doesn't have: started from inside a folder, Orbis would run that folder's.
    #[cfg(windows)]
    // SAFETY: only narrows where this process looks.
    unsafe {
        use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, SetDefaultDllDirectories};
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS)
    };
    let commands = commands();
    let mut builder = tauri::Builder::default();
    if cfg!(target_os = "macos") {
        builder = builder.menu(mac_menu).on_menu_event(|app, event| {
            if event.id() == "quit" {
                match app.get_webview_window("main") {
                    Some(w) => drop(w.close()),
                    None => app.exit(0),
                }
            }
        });
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol("vault", |ctx, request, responder| {
            let vault = ctx.app_handle().try_state::<App>().map(|a| a.folder().ix.v.clone());
            let ours = ctx.webview_label() == "main";
            let preview = ctx.app_handle().try_state::<crate::project::Preview>().filter(|_| ours);
            if let Some(page) = preview.and_then(|p| p.take(request.uri().path())) {
                return responder.respond(page);
            }
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(match vault.filter(|_| ours) {
                    Some(v) => crate::files::serve(&v, &request, app_origin()),
                    None => tauri::http::Response::builder().status(404).body(Vec::new()).unwrap_or_default(),
                });
            });
        })
        .invoke_handler(move |invoke| {
            if !trusted(&invoke.message) {
                eprintln!("orbis: refused {:?} from outside the app", invoke.message.command());
                invoke.resolver.reject("forbidden");
                return true;
            }
            commands(invoke)
        })
        .setup(move |app| {
            if let Err(e) = start(app.handle(), root) {
                // No window yet: say why, then quit.
                let handle = app.handle().clone();
                app.dialog()
                    .message(format!("{e:#}"))
                    .title("Orbis can't open your vault")
                    .kind(MessageDialogKind::Error)
                    .show(move |_| handle.exit(1));
            }
            Ok(())
        })
        .run(tauri::generate_context!())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_presenter_view_fits_a_scaled_screen() {
        // The screen's corner and its room without a taskbar in real pixels, and its scaling.
        for (x, y, w, h, scale) in [(0, 0, 1920, 984, 2.0), (0, 0, 1920, 1008, 1.5), (-2560, 60, 2560, 1380, 1.25), (1920, 0, 3840, 2064, 1.0)] {
            let work = tauri::PhysicalRect { position: (x, y).into(), size: (w, h).into() };
            let (at, size) = presenter_place(&work, scale);
            let (left, top) = (at.x * scale, at.y * scale);
            // The smallest it can be is 640x420, and a title bar is about 32.
            let (right, bottom) = (left + size.width.max(640.0) * scale, top + (size.height.max(420.0) + 32.0) * scale);
            assert!(left >= x.into() && top >= y.into() && right <= f64::from(x) + f64::from(w) && bottom <= f64::from(y) + f64::from(h), "{w}x{h} at {scale}: {left},{top} to {right},{bottom}");
        }
    }

    #[test]
    fn save_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        let saves = Saves::default();
        std::fs::write(v.root.join("notes/a.md"), "one").unwrap();
        let first = doc(&v, "notes/a.md").unwrap().revision;
        let second = save(&v, &saves, "notes/a.md", "two", &first).unwrap();
        let stale = save(&v, &saves, "notes/a.md", "lost", &first).unwrap_err().to_string();
        assert!(stale.starts_with("CONFLICT"), "{stale}");
        assert_eq!(v.read_raw("notes/a.md").unwrap(), b"two");
        save(&v, &saves, "notes/a.md", "three", &second).unwrap();
        assert_eq!(v.history("notes/a.md").unwrap().len(), 1, "one snapshot per interval");
        // "Keep mine" over an agent's edit must leave the agent's version in history.
        std::fs::write(v.root.join("notes/a.md"), "agent").unwrap();
        let theirs = doc(&v, "notes/a.md").unwrap().revision;
        let second = save(&v, &saves, "notes/a.md", "mine", &theirs).unwrap();
        let history = v.history("notes/a.md").unwrap();
        assert_eq!(history.len(), 2);
        v.restore("notes/a.md", &history[0]).unwrap();
        assert_eq!(v.read_raw("notes/a.md").unwrap(), b"agent");
        std::fs::write(v.root.join("notes/a.md"), "mine").unwrap();
        std::fs::remove_file(v.root.join("notes/a.md")).unwrap();
        for (path, raw) in [("pdfs/x.pdf", &b"%PDF-1.4"[..]), ("notes/latin.md", b"caf\xe9")] {
            v.write_raw(path, raw).unwrap();
            assert!(save(&v, &saves, path, "---\ntheme: dark\n---\n", &v.revision(path).unwrap()).is_err(), "{path}");
            assert_eq!(v.read_raw(path).unwrap(), raw);
        }
        let gone = save(&v, &saves, "notes/a.md", "back", &second).unwrap_err().to_string();
        assert!(gone.starts_with("CONFLICT"), "{gone}");
    }

    #[test]
    fn urls() {
        let url = |s: &str| Url::parse(s).unwrap();
        assert!(is_app_url(&url(app_origin())));
        for bad in ["http://vault.localhost/a.html", "vault://localhost/a.html", "https://example.com/", "null:"] {
            assert!(!is_app_url(&url(bad)), "{bad}");
        }
        for good in ["http://localhost:3000/", "https://127.0.0.1:8443/a?b#c"] {
            assert!(is_local_site(&url(good)), "{good}");
            assert!(cfg!(windows) || may_navigate(&url(good)), "{good}");
        }
        for bad in [
            "http://localhost.example.com:3000/", "http://vault.localhost:1/", "http://ipc.localhost/create", "http://127.0.0.2/", "http://0.0.0.0/",
            "http://[::1]/", "http://user:pass@localhost:3000/", "http://user@127.0.0.1:1/", "http://localhost:80@example.com/", "ws://localhost:1/", "file://localhost/x",
        ] {
            assert!(!is_local_site(&url(bad)), "{bad}");
        }
        assert!(is_web("https://x.dev/a"));
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "HTTPx://a", "calc", "vault://localhost/a"] {
            assert!(!is_web(bad), "{bad}");
        }
    }

    #[test]
    fn any_text_opens_and_nothing_else() {
        for ok in ["a.c", "Makefile", "x.weird", "a.json", "a.md"] {
            assert_eq!(as_text(ok, "é = 1\r\n".into()).as_deref(), Ok("é = 1\r\n"), "{ok}");
        }
        assert!(as_text("a.dat", vec![1, 0, 2]).is_err());
        assert!(as_text("a.txt", vec![0xff, 0xfe]).is_err());
        assert!(as_text("a.png", b"text".into()).is_err());
        assert!(as_text("a.c", vec![b'a'; MAX_TEXT + 1]).is_err());
    }

    #[test]
    fn a_file_that_does_not_open_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        let big = "x".repeat(MAX_TEXT + 1).into_bytes();
        let utf16 = b"\xff\xfeh\0i\0".to_vec();
        for (path, raw, why) in [
            ("fine.md", b"hi".to_vec(), None),
            ("big.txt", big.clone(), Some("big")),
            ("big.rs", big.clone(), Some("big")),
            ("big.weird", big.clone(), Some("big")),
            ("notepad.txt", utf16.clone(), Some("utf16")),
            ("notepad.ini", utf16.clone(), Some("utf16")),
            ("other-end.md", b"\xfe\xff\0h\0i".to_vec(), Some("utf16")),
            // Its size is not what keeps it closed.
            ("long.md", [utf16, big.clone()].concat(), Some("utf16")),
            ("western.md", b"caf\xe9".to_vec(), Some("encoding")),
            ("western.py", b"caf\xe9".to_vec(), Some("encoding")),
            ("picture.txt", b"\x89PNG\r\n\x1a\n\0\0".to_vec(), Some("binary")),
            ("some.dat", vec![1, 0, 2], Some("binary")),
            ("film.mp4", big, Some("binary")),
        ] {
            std::fs::write(dir.path().join(path), raw).unwrap();
            let d = serde_json::to_value(doc(&v, path).unwrap()).unwrap();
            assert_eq!((d["text"].as_bool(), d["why"].as_str()), (Some(why.is_none()), why), "{path}");
        }
        // The task list can still show a box in a file that is too big: ticking it doesn't blame the wrong thing.
        let r = v.revision("big.txt").unwrap();
        let said = save(&v, &Saves::default(), "big.txt", "x", &r).unwrap_err().to_string();
        assert!(said.contains("big.txt") && !said.contains("isn't a text file"), "{said}");
    }

    #[cfg(windows)]
    #[test]
    fn a_file_another_program_holds_is_named() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        std::fs::write(dir.path().join("held.md"), "x").unwrap();
        let _held = std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.path().join("held.md")).unwrap();
        let said = text(doc(&v, "held.md")).err().unwrap();
        assert!(said.starts_with("open held.md: "), "{said}");
    }

    #[test]
    fn new_text_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        assert!(new_text(&v, "notes/daily/2026-01-01.md", "a").unwrap());
        assert!(!new_text(&v, "notes/daily/2026-01-01.md", "b").unwrap());
        assert_eq!(v.read_raw("notes/daily/2026-01-01.md").unwrap(), b"a");
        assert!(new_text(&v, "x/Tasks.view.json", "{}").unwrap());
        assert!(new_text(&v, "x/main.rs", "").unwrap());
        for bad in ["a.png", "../a.md", ".orbis/a.md"] {
            assert!(new_text(&v, bad, "x").is_err(), "{bad}");
        }
    }

    #[test]
    fn creates() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        assert_eq!(new_file(&v, "note", "Hello World", None).unwrap(), "notes/hello-world.md");
        assert_eq!(new_file(&v, "note", " ", None).unwrap(), "notes/untitled.md");
        assert_eq!(new_file(&v, "note", "", None).unwrap(), "notes/untitled-2.md");
        assert_eq!(v.read_raw("notes/untitled.md").unwrap(), b"# ");
        assert!(new_file(&v, "pdf", "x", None).is_err());
        assert!(new_file(&v, "nope", "x", None).is_err());
        assert_eq!(new_file(&v, "note", "In", Some("work/q1")).unwrap(), "work/q1/in.md");
        assert_eq!(new_file(&v, "note", "In", Some("work/q1")).unwrap(), "work/q1/in-2.md");
        assert_eq!(new_file(&v, "page", "Top", Some("")).unwrap(), "top.html");
        for bad in ["../out", ".orbis", "a/.b"] {
            assert!(new_file(&v, "note", "x", Some(bad)).is_err(), "{bad}");
        }
        assert!(v.read_raw("work/q1/in.md").unwrap().ends_with(b"# In\n\n"));
    }

    #[test]
    fn a_save_never_makes_a_file_too_big_to_save_again() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        v.write_raw("notes/a.md", b"one").unwrap();
        let r = v.revision("notes/a.md").unwrap();
        let said = save(&v, &Saves::default(), "notes/a.md", &"x".repeat(MAX_TEXT + 1), &r).unwrap_err().to_string();
        assert!(said.starts_with("Can't save") && said.contains("8 MB"), "{said}");
        assert_eq!(v.read_raw("notes/a.md").unwrap(), b"one");
        save(&v, &Saves::default(), "notes/a.md", &"x".repeat(MAX_TEXT), &r).unwrap();
        assert!(doc(&v, "notes/a.md").unwrap().text);
    }

    #[test]
    fn saves_images_by_content() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        let png = b"\x89PNG\r\n\x1a\nrest";
        let first = new_image(&v, png).unwrap();
        assert!(first.starts_with("images/pasted-") && first.ends_with(".png"), "{first}");
        assert_ne!(new_image(&v, png).unwrap(), first, "never overwrites");
        assert_eq!(v.read_raw(&first).unwrap(), png);
        for bad in [&b"<svg onload=alert(1)>"[..], b"MZ\x90", b""] {
            assert!(new_image(&v, bad).is_err());
        }
        assert!(new_image(&v, &vec![0xff; MAX_IMAGE + 1]).is_err());
    }

    #[test]
    fn imports_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("a.md"), "mine").unwrap();
        let f = Folder::open(dir.path(), |_| {}).unwrap();
        let src = outside.path().join("a.md");
        let (added, status) = import_all(&f, &[src.clone(), outside.path().into(), "a.md".into(), src]);
        assert_eq!(added, ["notes/a.md", "notes/a-2.md"]);
        assert!(status.unwrap_err().contains("not folders"));
        assert!(revealable(&f.ix.v, "notes/a.md").is_ok());
        for bad in ["..", "../x", "notes/none.md", ".orbis"] {
            assert!(revealable(&f.ix.v, bad).is_err(), "{bad}");
        }
        assert!(recent(&dir.path().join("none.json"), "/etc").is_err());
    }
}
