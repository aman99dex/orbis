//! The coding agents on this computer, started with Orbis's own MCP server (this program, run as
//! `orbis mcp -root FOLDER`) named on their command line, so no settings file of theirs is touched
//! and nothing is written into the folder. This only says what to run: `terminal_run` runs it, and
//! asks for trust first.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::json;
use tauri::State;

use crate::gui::{App, Cmd, text};

/// This program, for an agent to run as its MCP server. Inside an AppImage the running binary lives in a temporary mount.
pub fn own_exe() -> PathBuf {
    let exe = std::env::current_exe().ok();
    let appdir = std::env::var_os("APPDIR").map(PathBuf::from);
    let image = std::env::var_os("APPIMAGE").filter(|_| exe.as_ref().is_some_and(|e| crate::update::own_appimage(e, appdir.as_deref())));
    image.map(PathBuf::from).or(exe).unwrap_or_else(|| "orbis".into())
}

/// The words that start this agent in the open folder.
#[tauri::command(async)]
pub fn agent_words(app: State<App>, agent: String) -> Cmd<Vec<String>> {
    text(words(&agent, &own_exe(), &app.folder().ix.v.root, &app.trust_file().with_file_name("agents")))
}

/// `dir` is the app's own, for the one agent that reads its servers from a file.
fn words(agent: &str, exe: &Path, root: &Path, dir: &Path) -> Result<Vec<String>> {
    let exe = utf8(exe)?;
    let args = ["mcp", "-root", utf8(root)?];
    Ok(match agent {
        // Added to the person's own servers, as there is no --strict-mcp-config. A file, because
        // Windows can't hand JSON's quotes to a .cmd.
        "claude" => {
            let mut hash = DefaultHasher::new();
            root.hash(&mut hash);
            let file = dir.join(format!("claude-{:016x}.json", hash.finish()));
            // Claude expands ${NAME} inside this file. Each `${` is written as the default of a
            // variable nobody sets, which arrives as the literal text.
            let literal = |s: &str| s.replace("${", "${ORBIS_NONE:-${}");
            let config = json!({ "mcpServers": { "orbis": { "command": literal(exe), "args": args.map(literal) } } });
            std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&file, format!("{config:#}"))).with_context(|| format!("couldn't write {}", file.display()))?;
            vec!["claude".into(), "--mcp-config".into(), utf8(&file)?.into()]
        }
        "codex" => {
            let args = args.iter().map(|a| toml(a)).collect::<Result<Vec<_>>>()?.join(", ");
            vec!["codex".into(), "-c".into(), format!("mcp_servers.orbis.command = {}", toml(exe)?), "-c".into(), format!("mcp_servers.orbis.args = [{args}]")]
        }
        // Gemini CLI takes no server on its command line, and skips a settings file named by an
        // environment variable unless an administrator owns it, so it starts as it is.
        // https://github.com/google-gemini/gemini-cli/blob/main/packages/cli/src/config/settings.ts
        "gemini" => vec!["gemini".into()],
        _ => bail!("no such agent: {agent}"),
    })
}

fn utf8(p: &Path) -> Result<&str> {
    p.to_str().with_context(|| format!("an agent can't be given this path: {}", p.display()))
}

/// A TOML string that keeps backslashes as they are, and needs no `"`.
fn toml(s: &str) -> Result<String> {
    if s.chars().any(char::is_control) || s.contains("'''") {
        bail!("an agent can't be given this path: {s:?}");
    }
    Ok(if s.contains('\'') { format!("'''{s}'''") } else { format!("'{s}'") })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\Orbis\orbis.exe";

    #[test]
    fn claude_reads_a_file_with_the_paths_as_they_are() {
        let tmp = tempfile::tempdir().unwrap();
        let (dir, root) = (tmp.path().join("app config"), r#"C:\Users\O'Brien\My "notes" (नोट é)"#);
        let w = words("claude", Path::new(EXE), Path::new(root), &dir).unwrap();
        assert_eq!(w[..2], ["claude", "--mcp-config"]);
        let file = Path::new(&w[2]);
        assert!(file.starts_with(&dir));
        let said: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        assert_eq!(said, json!({ "mcpServers": { "orbis": { "command": EXE, "args": ["mcp", "-root", root] } } }));
        // Each folder has its own file, so two agents in two folders don't cross.
        let other = words("claude", Path::new(EXE), Path::new("elsewhere"), &dir).unwrap();
        assert_ne!(other[2], w[2]);
    }

    #[test]
    fn claude_is_not_left_to_expand_a_folders_name() {
        let tmp = tempfile::tempdir().unwrap();
        let w = words("claude", Path::new(EXE), Path::new(r"C:\a ${HOME} b"), tmp.path()).unwrap();
        let said: serde_json::Value = serde_json::from_slice(&std::fs::read(&w[2]).unwrap()).unwrap();
        assert_eq!(said["mcpServers"]["orbis"]["args"][2], r"C:\a ${ORBIS_NONE:-${}HOME} b");
    }

    #[test]
    fn codex_gets_toml_that_a_cmd_file_can_be_given() {
        let none = Path::new("unused");
        let w = words("codex", Path::new(EXE), Path::new(r"D:\नोट (1)&2"), none).unwrap();
        assert_eq!(w, [
            "codex",
            "-c",
            r"mcp_servers.orbis.command = 'C:\Program Files\Orbis\orbis.exe'",
            "-c",
            r"mcp_servers.orbis.args = ['mcp', '-root', 'D:\नोट (1)&2']",
        ]);
        let quoted = words("codex", Path::new(EXE), Path::new(r"C:\O'Brien"), none).unwrap();
        assert_eq!(quoted[4], r"mcp_servers.orbis.args = ['mcp', '-root', '''C:\O'Brien''']");
        for w in [w, quoted] {
            crate::programs::check_args(Path::new("codex.cmd"), w[1..].iter().map(String::as_str)).unwrap();
        }
        for bad in ["a'''b", "a\nb"] {
            assert!(words("codex", Path::new(EXE), Path::new(bad), none).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn gemini_starts_as_it_is_and_nothing_else_starts() {
        let none = Path::new("unused");
        assert_eq!(words("gemini", Path::new(EXE), Path::new("r"), none).unwrap(), ["gemini"]);
        for bad in ["", "sh", "claude.exe"] {
            assert!(words(bad, Path::new(EXE), Path::new("r"), none).is_err(), "{bad}");
        }
    }
}
