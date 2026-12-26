//! Updates from GitHub Releases, through tauri-plugin-updater. Only this side talks to the
//! network, and only once tauri.conf.json holds the public key releases are signed with: without
//! it nothing is offered. The page gets these five commands and none of the plugin's own.
//! Checking sends the request and nothing else, and installing needs the person's click.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tauri::utils::config::BundleType;
use tauri::ipc::Channel;
use tauri::utils::platform::bundle_type;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::gui::Cmd;
use crate::terminal::Terminals;

/// The newer version the last check found, and its file once it is downloaded and verified.
type Found = Option<(Update, Option<Vec<u8>>)>;

#[derive(Default)]
struct Updates(Mutex<Found>);

impl Updates {
    fn slot(&self) -> MutexGuard<'_, Found> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Serialize)]
pub struct Ready {
    version: String,
    /// Why this copy can't install it itself.
    blocked: Option<&'static str>,
    /// Its file is here already, verified, waiting for the restart.
    downloaded: bool,
}

const OFF: &str = "updates aren't set up in this build";
/// Shown as it is (lib/Update.svelte).
const CAPTURE: &str = "Close quick capture, then try again.";

/// The plugin refuses to start without a key, and there is nothing to verify with anyway.
fn has_key(config: Option<&Value>) -> bool {
    config.and_then(|c| c.get("pubkey")).and_then(Value::as_str).is_some_and(|k| !k.trim().is_empty())
}

pub fn init(handle: &AppHandle) {
    if !has_key(handle.config().plugins.0.get("updater")) {
        return;
    }
    match handle.plugin(tauri_plugin_updater::Builder::new().build()) {
        Ok(()) => {
            handle.manage(Updates::default());
        }
        Err(e) => eprintln!("orbis: updates: {e}"),
    }
}

/// Releases hold nothing for other processors: such a copy was built from the source.
fn released(os: &str, arch: &str) -> bool {
    os == "macos" || arch == "x86_64"
}

/// Why this copy can't replace itself, if it can't.
fn blocked(os: &str, arch: &str, bundle: Option<BundleType>, exe: &Path, appimage: Option<&Path>, writable: impl Fn(&Path) -> bool) -> Option<&'static str> {
    const OTHER: &str = "This copy of Orbis can't update itself.";
    match (os, bundle) {
        _ if !released(os, arch) => Some(OTHER),
        ("windows", Some(BundleType::Nsis)) => None,
        ("windows", None) => Some("This portable copy can't update itself."),
        ("linux", Some(BundleType::Deb)) => Some("The .deb package can't update itself."),
        ("linux", Some(BundleType::AppImage)) => match appimage.and_then(Path::parent) {
            Some(dir) if writable(dir) => None,
            Some(_) => Some("Orbis can't write to the folder its AppImage is in."),
            None => Some(OTHER),
        },
        // Orbis.app/Contents/MacOS/orbis. A disk image, or a download macOS runs from a
        // hidden copy, is read-only.
        ("macos", _) => match exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app")).and_then(Path::parent) {
            Some(dir) if writable(dir) => None,
            Some(dir) if dir.starts_with("/Volumes") || dir.iter().any(|d| d == "AppTranslocation") => Some("Move Orbis to the Applications folder in Finder, then open it from there."),
            Some(_) => Some("Orbis can't replace itself where it is. Move it to a folder you can write to."),
            None => Some(OTHER),
        },
        _ => Some(OTHER),
    }
}

fn writable(dir: &Path) -> bool {
    tempfile::tempfile_in(dir).is_ok()
}

/// Whether $APPIMAGE is the file this program runs from. Programs started from another AppImage, an
/// editor's terminal say, inherit that one's name: installing would put Orbis in its place, and agents
/// would start it instead of Orbis.
pub(crate) fn own_appimage(exe: &Path, appdir: Option<&Path>) -> bool {
    appdir.is_none_or(|d| d.canonicalize().is_ok_and(|d| exe.starts_with(d)))
}

fn why_not(handle: &AppHandle) -> Option<&'static str> {
    let exe = std::env::current_exe().unwrap_or_default();
    #[cfg(target_os = "linux")]
    let appimage = {
        let env = handle.env();
        env.appimage.map(std::path::PathBuf::from).filter(|_| own_appimage(&exe, env.appdir.as_deref().map(Path::new)))
    };
    #[cfg(not(target_os = "linux"))]
    let appimage: Option<std::path::PathBuf> = {
        let _ = handle;
        None
    };
    blocked(std::env::consts::OS, std::env::consts::ARCH, bundle_type(), &exe, appimage.as_deref(), writable)
}

#[tauri::command(async)]
pub fn update_offered(handle: AppHandle) -> bool {
    handle.try_state::<Updates>().is_some()
}

#[tauri::command]
pub async fn update_check(handle: AppHandle) -> Cmd<Option<Ready>> {
    let state = handle.try_state::<Updates>().ok_or(OFF)?;
    let at_exit = handle.clone();
    let mut updater = handle.updater_builder();
    if !released(std::env::consts::OS, std::env::consts::ARCH) {
        // It still hears of a newer version, where the plugin would only fail to find its file.
        updater = updater.target(format!("{}-x86_64", std::env::consts::OS));
    }
    let updater = updater
        .timeout(Duration::from_secs(20))
        // Windows runs this before it starts the installer, which may still refuse. The plugin's
        // own hook hides every window, so Orbis would go on unseen; with this one nothing is
        // touched, and the exit that follows a started installer ends the terminals too. Claude Code
        // could outlast that, and the person has been warned.
        .on_before_exit(move || {
            at_exit.state::<crate::acp::Agent>().close();
            at_exit.state::<crate::lsp::Servers>().close_all();
        })
        .build()
        .map_err(|e| e.to_string())?;
    let found = updater.check().await.map_err(|e| e.to_string())?;
    let blocked = why_not(&handle);
    let mut slot = state.slot();
    // Looking again must not throw away what was downloaded of the same version.
    let kept = slot.take();
    *slot = found.map(|mut u| {
        u.timeout = Some(Duration::from_secs(3600)); // the 20 s above is for asking; the file is 100 MB
        let bytes = kept.filter(|(old, _)| old.version == u.version && old.signature == u.signature).and_then(|(_, b)| b);
        (u, bytes)
    });
    Ok(slot.as_ref().map(|(u, b)| Ready { version: u.version.clone(), blocked, downloaded: b.is_some() }))
}

/// Fetches the file and checks its signature. Nothing is installed, so typing can go on meanwhile.
#[tauri::command]
pub async fn update_download(handle: AppHandle, progress: Channel<u8>) -> Cmd<()> {
    if let Some(why) = why_not(&handle) {
        return Err(why.into());
    }
    let state = handle.try_state::<Updates>().ok_or(OFF)?;
    let taken = state.slot().take();
    let (update, mut bytes) = taken.ok_or("check for updates first")?;
    let mut done = Ok(());
    if bytes.is_none() {
        let (mut got, mut said) = (0u64, 0);
        let count = |n: usize, total: Option<u64>| {
            got += n as u64;
            let percent = total.and_then(|t| (got * 100).checked_div(t)).map_or(0, |p| p.min(100) as u8);
            if percent > said {
                said = percent;
                let _ = progress.send(percent);
            }
        };
        match update.download(count, || {}).await {
            Ok(b) => bytes = Some(b),
            Err(e) => {
                eprintln!("orbis: update: {e}");
                done = Err(e.to_string());
            }
        }
    }
    *state.slot() = Some((update, bytes));
    done
}

/// How many others run from this same exe: the Windows installer closes them, among them other
/// windows and agents' `orbis mcp`. Elsewhere they keep running.
#[tauri::command(async)]
pub fn update_others() -> usize {
    std::env::current_exe().map_or(0, |exe| running(&exe))
}

#[cfg(not(windows))]
fn running(_: &Path) -> usize {
    0
}

/// Processes of exactly this program, besides this one and those started under it (the PDF reader, the agent panel's `orbis mcp`).
#[cfg(windows)]
fn running(exe: &Path) -> usize {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    let me = std::process::id();
    let want = exe.to_string_lossy().to_lowercase();
    let (mut all, mut ours) = (Vec::new(), vec![me]);
    let mut found = 0;
    // SAFETY: the documented way to list processes; sizes are set before the calls that read them,
    // and every handle opened is closed.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return 0;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e);
        while more != 0 {
            all.push((e.th32ProcessID, e.th32ParentProcessID));
            more = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
        let mut i = 0;
        while let Some(&parent) = ours.get(i) {
            ours.extend(all.iter().filter(|(id, p)| *p == parent && !ours.contains(id)).map(|(id, _)| *id).collect::<Vec<_>>());
            i += 1;
        }
        for (id, _) in all {
            if !ours.contains(&id) {
                let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
                if !process.is_null() {
                    let mut path = [0u16; 1024];
                    let mut len = path.len() as u32;
                    if QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len) != 0 && String::from_utf16_lossy(&path[..len as usize]).to_lowercase() == want {
                        found += 1;
                    }
                    CloseHandle(process);
                }
            }
        }
    }
    found
}

/// What the page gets when installing fails. macOS may not get the old app back to its place, and then
/// the person must hear where it is: shown as it is (lib/Update.svelte).
fn failed(e: &tauri_plugin_updater::Error) -> String {
    match e {
        tauri_plugin_updater::Error::PreviousAppNotRestored(at) => format!("Orbis was moved to {}. Move it back, or download Orbis again.", at.display()),
        e => e.to_string(),
    }
}

/// Installs what was downloaded and restarts. The page saves what is typed before it calls this.
#[tauri::command(async)]
pub fn update_install(handle: AppHandle) -> Cmd<()> {
    if let Some(why) = why_not(&handle) {
        return Err(why.into());
    }
    if handle.get_webview_window("capture").is_some() {
        return Err(CAPTURE.into());
    }
    let state = handle.try_state::<Updates>().ok_or(OFF)?;
    let slot = state.slot();
    let Some((update, Some(bytes))) = slot.as_ref() else {
        return Err("download it first".into());
    };
    // On Windows a started installer ends the process inside this call; an error leaves us as we were.
    update.install(bytes).map_err(|e| {
        eprintln!("orbis: update: {e}");
        failed(&e)
    })?;
    handle.state::<Terminals>().close_all();
    handle.state::<crate::acp::Agent>().close();
    handle.state::<crate::lsp::Servers>().close_all();
    handle.restart()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn offered_only_with_a_key() {
        for none in [None, Some(json!({})), Some(json!({ "pubkey": "" })), Some(json!({ "pubkey": "  " })), Some(json!({ "pubkey": 1 }))] {
            assert!(!has_key(none.as_ref()), "{none:?}");
        }
        assert!(has_key(Some(&json!({ "pubkey": "abc" }))));
    }

    #[test]
    fn config_asks_the_releases_over_https() {
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater = &config["plugins"]["updater"];
        assert_eq!(updater["endpoints"], json!(["https://github.com/aman99dex/orbis/releases/latest/download/latest.json"]));
        assert!(updater.as_object().unwrap().keys().all(|k| !k.starts_with("dangerous")));
        // latest.json's version isn't signed; without this an old release could pose as a new one.
        assert_eq!(updater["requireSignedVersion"], json!(true));
        // Set only in the release job, or every build would need the private key.
        assert!(config["bundle"]["createUpdaterArtifacts"].is_null());
    }

    #[test]
    fn what_can_replace_itself() {
        let (yes, no) = (|_: &Path| true, |_: &Path| false);
        let exe = Path::new("/Applications/Orbis.app/Contents/MacOS/orbis");
        let image = Some(Path::new("/home/a/Orbis.AppImage"));
        assert_eq!(blocked("windows", "x86_64", Some(BundleType::Nsis), exe, None, no), None);
        assert!(blocked("windows", "x86_64", None, exe, None, yes).unwrap().contains("portable"));
        assert!(blocked("linux", "x86_64", Some(BundleType::Deb), exe, None, yes).unwrap().contains(".deb"));
        assert_eq!(blocked("linux", "x86_64", Some(BundleType::AppImage), exe, image, yes), None);
        assert!(blocked("linux", "x86_64", Some(BundleType::AppImage), exe, image, no).is_some());
        assert!(blocked("linux", "x86_64", Some(BundleType::AppImage), exe, None, yes).is_some());
        assert!(blocked("linux", "x86_64", None, exe, None, yes).is_some());
        assert_eq!(blocked("macos", "x86_64", Some(BundleType::App), exe, None, |d| d == Path::new("/Applications")), None);
        assert!(blocked("macos", "x86_64", Some(BundleType::App), exe, None, no).is_some());
        assert!(blocked("macos", "x86_64", Some(BundleType::App), Path::new("/src/target/release/orbis"), None, yes).is_some());
        // An admin may be able to write there; a disk image or macOS's hidden copy has to be moved.
        for hidden in ["/Volumes/Orbis/Orbis.app/Contents/MacOS/orbis", "/private/var/folders/x/T/AppTranslocation/1-2/d/Orbis.app/Contents/MacOS/orbis"] {
            assert!(blocked("macos", "aarch64", Some(BundleType::App), Path::new(hidden), None, no).unwrap().contains("Applications"));
        }
        assert_eq!(blocked("macos", "aarch64", Some(BundleType::App), exe, None, yes), None);
        // No release has a file for these.
        assert!(blocked("linux", "aarch64", Some(BundleType::AppImage), exe, image, yes).is_some());
        assert!(blocked("windows", "aarch64", Some(BundleType::Nsis), exe, None, yes).is_some());
    }

    #[test]
    fn another_programs_appimage_is_not_ours() {
        let dir = tempfile::tempdir().unwrap();
        let (ours, theirs) = (dir.path().join(".mount_Orbis"), dir.path().join(".mount_Editor"));
        std::fs::create_dir_all(&ours).unwrap();
        std::fs::create_dir_all(&theirs).unwrap();
        let exe = ours.canonicalize().unwrap().join("usr/bin/orbis");
        assert!(own_appimage(&exe, Some(&ours)));
        assert!(own_appimage(&exe, None));
        assert!(!own_appimage(&exe, Some(&theirs)));
        assert!(!own_appimage(&exe, Some(&dir.path().join("gone"))));
    }

    #[test]
    fn says_where_the_old_app_went() {
        let said = failed(&tauri_plugin_updater::Error::PreviousAppNotRestored("/Users/a/Orbis (previous version).app".into()));
        assert!(said.starts_with("Orbis was moved to /Users/a/Orbis (previous version).app."), "{said}");
    }

    #[cfg(windows)]
    #[test]
    fn finds_others_running_from_a_path() {
        let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let ping = system.join("ping.exe");
        let run = |args: &str| std::process::Command::new(system.join("cmd.exe")).args(["/c", args]).spawn().unwrap();
        let seen = || {
            (0..40).any(|_| {
                std::thread::sleep(Duration::from_millis(50));
                running(&ping) > 0
            })
        };
        // Started under us, at whatever depth, it is ours.
        let mut shell = run("ping -n 4 127.0.0.1 >nul");
        assert!(!seen());
        shell.wait().unwrap();
        // This shell ends at once, so its ping is on its own.
        run("start /b ping -n 6 127.0.0.1 >nul").wait().unwrap();
        assert!(seen());
        assert_eq!(running(&system.join("no-such-program.exe")), 0);
    }

    #[test]
    fn writable_folders() {
        let dir = tempfile::tempdir().unwrap();
        assert!(writable(dir.path()));
        assert!(!writable(&dir.path().join("missing")));
    }
}
