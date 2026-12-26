//! Quick capture: a global shortcut opens a small box, and what is typed there is added
//! to today's note. The box is its own window, with a capability that allows only
//! `capture_append` and `capture_close`; `trusted` and the `vault` scheme apply to it too.

use anyhow::{Result, bail};
use chrono::NaiveDateTime;
use orbis_vault::Vault;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcut, GlobalShortcutExt, ShortcutState};

use crate::gui::{self, App, Cmd};

const MAX: usize = 64 << 10;

/// Adds `text` to today's note as a timed list line, making the note if needed.
/// The caller holds the folder lock.
fn append(v: &Vault, text: &str, now: NaiveDateTime) -> Result<String> {
    let text = text.replace("\r\n", "\n");
    let text = text.trim();
    if text.len() > MAX {
        bail!("that is too long for quick capture");
    }
    let date = now.format("%Y-%m-%d").to_string();
    let path = format!("notes/daily/{date}.md");
    let was = if v.resolve(&path)?.exists() { Some(v.read_raw(&path)?) } else { None };
    // Our UTF-8 line in a file saved another way would leave it readable by no program.
    if was.as_ref().is_some_and(|w| w.contains(&0) || std::str::from_utf8(w).is_err()) {
        bail!("Nothing was added: {path} isn't saved as UTF-8. Save it again as UTF-8 in a text editor, then press Enter here again.");
    }
    let mut body = was.clone().unwrap_or_else(|| {
        let fill = |t: String| {
            // The same two fields `fill` in frontend/src/lib/notes.ts knows.
            let mut out = t;
            for name in ["date", "title"] {
                for field in [format!("{{{{{name}}}}}"), format!("{{{{ {name} }}}}")] {
                    out = out.replace(&field, &date);
                }
            }
            out
        };
        let template = v.read_raw("templates/daily.md").ok().and_then(|raw| String::from_utf8(raw).ok());
        template.map_or_else(|| format!("# {date}\n\n"), fill).into_bytes()
    });
    // The file keeps its own line endings, and nothing already in it changes.
    let eol = if body.windows(2).any(|w| w == b"\r\n") { "\r\n" } else { "\n" };
    if !body.is_empty() && !body.ends_with(b"\n") {
        body.extend_from_slice(eol.as_bytes());
    }
    let line = format!("- {} {}\n", now.format("%H:%M"), text.replace('\n', "\n  ")).replace('\n', eol);
    body.extend_from_slice(line.as_bytes());
    match was {
        Some(was) => v.replace_raw(&path, &was, &body)?,
        None => v.write_new(&path, &body)?,
    }
    Ok(path)
}

#[tauri::command(async)]
pub fn capture_append(handle: AppHandle, app: State<App>, text: String) -> Cmd<()> {
    if !text.trim().is_empty() {
        let f = app.folder();
        let path = {
            let _guard = (gui::lock(&f.saves), gui::text(f.ix.v.lock())?);
            gui::text(append(&f.ix.v, &text, chrono::Local::now().naive_local()))?
        };
        gui::reindex(&f, &path);
        gui::changed(&handle, vec![path]);
    }
    capture_close(handle);
    Ok(())
}

#[tauri::command(async)]
pub fn capture_close(handle: AppHandle) {
    if let Some(w) = handle.get_webview_window("capture") {
        let _ = w.destroy();
    }
}

fn show(handle: &AppHandle) {
    if let Some(w) = handle.get_webview_window("capture") {
        let _ = w.set_focus();
        return;
    }
    let handle = handle.clone();
    // Building a window inside an event handler deadlocks on Windows.
    std::thread::spawn(move || {
        let window = WebviewWindowBuilder::new(&handle, "capture", WebviewUrl::App("index.html".into()))
            .title("Quick capture")
            .inner_size(460.0, 170.0)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .always_on_top(true)
            .center()
            .focused(true)
            .on_navigation(gui::is_app_url)
            .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
            .build();
        if let Err(e) = window {
            eprintln!("orbis: quick capture: {e}");
        }
    });
}

/// Without the plugin (no display server support) the app runs as before.
pub fn init(handle: &AppHandle) {
    // Wayland has no global shortcuts for apps to take.
    if cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return;
    }
    let plugin = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _, event| {
            if event.state == ShortcutState::Pressed {
                show(app);
            }
        })
        .build();
    if let Err(e) = handle.plugin(plugin) {
        eprintln!("orbis: global shortcut: {e}");
    }
}

/// An empty shortcut turns quick capture off.
#[tauri::command(async)]
pub fn set_capture_shortcut(handle: AppHandle, shortcut: String) -> Cmd<()> {
    if handle.try_state::<GlobalShortcut<tauri::Wry>>().is_none() {
        return Err("Global shortcuts aren't available on this system.".into());
    }
    let keys = handle.global_shortcut();
    keys.unregister_all().map_err(|e| e.to_string())?;
    if !shortcut.is_empty() {
        keys.register(shortcut.as_str()).map_err(|_| "Another app is using that shortcut.".to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        let now = chrono::NaiveDate::from_ymd_opt(2026, 1, 2).unwrap().and_hms_opt(9, 5, 0).unwrap();
        let path = append(&v, " one\ntwo ", now).unwrap();
        assert_eq!(path, "notes/daily/2026-01-02.md");
        assert_eq!(v.read_raw(&path).unwrap(), b"# 2026-01-02\n\n- 09:05 one\n  two\n");
        std::fs::write(v.root.join(&path), "kept\r\nno newline").unwrap();
        append(&v, "x", now).unwrap();
        assert_eq!(v.read_raw(&path).unwrap(), b"kept\r\nno newline\r\n- 09:05 x\r\n");
        std::fs::remove_file(v.root.join(&path)).unwrap();
        v.write_raw("templates/daily.md", b"## {{ title }} on {{date}}\n").unwrap();
        append(&v, "y", now).unwrap();
        assert_eq!(v.read_raw(&path).unwrap(), b"## 2026-01-02 on 2026-01-02\n- 09:05 y\n");
        assert!(append(&v, &"a".repeat(MAX + 1), now).is_err());
        for other in [&b"caf\xe9\n"[..], b"\xff\xfeh\0i\0", b"h\0i\0"] {
            std::fs::write(v.root.join(&path), other).unwrap();
            assert!(append(&v, "z", now).unwrap_err().to_string().contains(&path));
            assert_eq!(v.read_raw(&path).unwrap(), other);
        }
    }
}
