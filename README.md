<img src="docs/banner.svg" width="100%" alt="Orbis. Notes, pages, PDFs and images in one folder that you and your agents both read.">

# Orbis: a local-first knowledge base for you and your AI coding agents (MCP)

Local-first context for humans and coding agents. One desktop app keeps your notes, code, drawings, HTML
pages, PDFs and images in a plain folder, lets you write, run, draw, organise and present them, shows how
they connect, and lets any MCP-capable agent (Claude Code, Claude Desktop, Cursor, Codex, …) search and write
to the same place. Your files stay on your machine unless you or a program you start
sends them somewhere. Written in Rust with [Tauri](https://tauri.app).

<img src="docs/pictures/write.png" width="100%" alt="A note with a table, tasks, maths and a diagram, its properties and connections beside it">

| | |
|---|---|
| <img src="docs/pictures/draw.png" alt="An Excalidraw drawing open in Orbis"> | <img src="docs/pictures/board.png" alt="Notes as a board with columns by status"> |
| <img src="docs/pictures/code.png" alt="A Python file open in the code editor"> | <img src="docs/pictures/styles.png" alt="Picking a style in the settings menu"> |
| <img src="docs/pictures/present.png" alt="A note shown as slides"> | <img src="docs/pictures/orbit.png" alt="The notes connected to one talk"> |

## Download

| Your computer | Download |
|---|---|
| **Windows 10/11** (installer, recommended) | [Orbis-Setup-windows-x64.exe](https://github.com/aman99dex/orbis/releases/latest/download/Orbis-Setup-windows-x64.exe): per-user install, no admin |
| **Windows** (portable, no install) | [orbis-windows-x64.exe](https://github.com/aman99dex/orbis/releases/latest/download/orbis-windows-x64.exe) |
| **macOS 11+** (Apple Silicon and Intel) | [Orbis-macos-universal.dmg](https://github.com/aman99dex/orbis/releases/latest/download/Orbis-macos-universal.dmg), or [the zip](https://github.com/aman99dex/orbis/releases/latest/download/Orbis-macos-universal.zip): drag Orbis.app to Applications |
| **Linux** x86_64, any distro | [Orbis-linux-x86_64.AppImage](https://github.com/aman99dex/orbis/releases/latest/download/Orbis-linux-x86_64.AppImage) |
| **Debian / Ubuntu** amd64 | [orbis-linux-amd64.deb](https://github.com/aman99dex/orbis/releases/latest/download/orbis-linux-amd64.deb): `sudo apt install ./orbis-linux-amd64.deb` |

All versions and checksums (`SHA256SUMS.txt`): [Releases](https://github.com/aman99dex/orbis/releases).

**Updates:** from 0.4.0 on, the Windows installer's copy, the macOS app and the AppImage look for a new version
once a day and install it only when you click. You can turn the looking off: [docs/updates.md](docs/updates.md).
If you have 0.3.0 or older, download the new version by hand once.

### First launch

The builds aren't code-signed, so your system warns you once.

- **Windows:** in the SmartScreen box click *More info* → *Run anyway*.
- **macOS:** run `xattr -dr com.apple.quarantine /Applications/Orbis.app`. Or open the app once, then go to
  *System Settings* → *Privacy & Security* → *Open Anyway*.
- **Linux AppImage:** `chmod +x Orbis-linux-x86_64.AppImage`, then run it.

### Linux notes

- The builds need Ubuntu 22.04, Debian 12 or something at least as new.
- If the AppImage says FUSE is missing, install `libfuse2` (`libfuse2t64` on Ubuntu 24.04+), or run it with
  `APPIMAGE_EXTRACT_AND_RUN=1`.
- A blank window on NVIDIA graphics: start with `WEBKIT_DISABLE_DMABUF_RENDERER=1`. Orbis sets this itself
  when it detects the NVIDIA driver.

## What you can do with it

On a Mac, read `Ctrl` as `⌘`. `Ctrl /` in the app lists every shortcut.

- **Write.** Markdown that formats as you type: headings, tables, tasks, code, callouts, `$maths$` and Mermaid
  diagrams are drawn in place, and turn back into plain text where your cursor is. Type `/` to insert something,
  `[[` to link a note. Paste a picture and it is saved next to your notes; paste from a web page and it becomes
  clean Markdown. Sections fold under their headings, and spelling is checked on Windows and macOS. The files stay ordinary `.md`.
- **Draw.** Excalidraw is built in and works offline. Drawings are standard `.excalidraw` files; show one inside a
  note with `![[flow.excalidraw]]`.
- **Present.** `F5` turns any note into slides, split on `---` or on headings. Themes, columns, steps, a laser and
  a pen, and a presenter window with your notes, the next slide and a timer. Export as PDF or as one HTML file.
- **Organise.** Give notes properties and see a folder as a table, a board or a calendar. One list of all tasks,
  one of all tags (rename or merge a tag everywhere). Pin the notes you use most, and drag files and folders where
  they belong: links to them keep working, and each note shows what links to it. **Orbit** (`Ctrl G`) draws the connections.
- **Find.** `Ctrl K` jumps to any file or command, `Alt ←` goes back. `Ctrl Shift F` finds and replaces
  across every note and code file, shows each change first, and can undo it. Text inside PDFs is searched too.
  A folder of 20,000 files shows its list in a second or two.
- **Make it yours.** Three styles, Orbit, Harbor and Daylight, each light and dark, in the settings menu, or follow
  your system.
- **Capture.** `Ctrl Shift Space`, from any app while Orbis is running, adds a line to today's note.
- **Code.** Any text file opens in a code editor with colours for its language, line numbers, folding and find.
  What you type saves itself. Make one with **New → Code file**, and rename it to change its type.
- **Run.** A button on a script or a note's code block runs it in the terminal, with the Python, Node, Go or other
  tool you have installed. Output goes into a note only when you press **Keep output**.
- **Code help.** *Turn on code help* under a code file gives completion, errors and definitions, from a language
  server you have installed (rust-analyzer, typescript-language-server, pyright, gopls, clangd and others).
- **Projects.** The palette's *Project scripts and preview* lists package.json, Cargo, Make and Go commands, to run
  with a click, and shows a local site in a sealed frame.
- **Terminal.** ``Ctrl+` `` opens your own shell (PowerShell, Command Prompt, Git Bash, zsh, bash) in the folder, in
  tabs. Programs go on while you read other notes, `Ctrl`+click opens a file that was printed, and nothing runs until
  you open it. Pages and agents connected over MCP can't reach it. **New agent** in its bar starts Claude Code,
  Codex or Gemini CLI, if installed, when you choose one.
- **Ask Claude.** A panel where Claude Code shows each change for you to accept before it is written. It needs
  Claude Code, signed in, and a helper (Node 22) that the panel offers to install. What it reads goes to Anthropic.
- **Split.** Two files, or a file and the terminal, side by side: drag a tab to one side, or *Open to the side*.
- **Git.** With git installed, see what changed, commit the files you tick and switch branches. It never
  pulls, pushes or throws changes away.
- **Read anything.** HTML pages, PDFs and images open in the same window. HTML runs in a sandbox that can't
  reach the app or your other files.
- **Work with agents.** What an agent changes through Orbis is marked in the note with its name, and you keep or
  undo it. An agent in the terminal can also edit files itself, which isn't marked. If you
  both edit at once, nothing is overwritten without asking.
- **Undo the past.** Earlier versions of every changed file are kept on your computer.
- **Nothing runs because you opened a file.** Orbis asks before it first runs a program for a folder:
  [what can start a program](docs/security.md).

### Coming from Notion or Obsidian

Choose *Bring notes in* from the settings menu.

- **Obsidian:** open your vault as it is. Wikilinks, embeds, aliases, nested tags, callouts and comments work, and
  nothing is moved or converted.
- **Notion:** export as *Markdown & CSV* (or HTML) and pick the zip. The ids go from the names, links are fixed,
  and database columns become properties. It all lands in a new folder.

There is no account and no sync service. To use the same notes on two computers, keep the folder in Dropbox,
OneDrive, iCloud, Syncthing or a Git repository.

## Build it yourself

You don't need to trust a download: the app builds on your own machine.

1. Install [Git](https://git-scm.com), [Node.js](https://nodejs.org) 22 or newer and
   [Rust](https://rustup.rs) (current stable).
2. Install what your system needs:
   - **Windows:** [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with
     *Desktop development with C++*. WebView2 is already part of Windows 10 (1803+) and 11.
   - **macOS:** `xcode-select --install`
   - **Debian / Ubuntu:**
     ```
     sudo apt update
     sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev \
       libayatana-appindicator3-dev librsvg2-dev patchelf xdg-utils
     ```
   - **Fedora:**
     ```
     sudo dnf install webkit2gtk4.1-devel openssl-devel curl wget file libappindicator-gtk3-devel \
       librsvg2-devel libxdo-devel
     sudo dnf group install c-development
     ```
   - **Arch:**
     ```
     sudo pacman -S --needed webkit2gtk-4.1 base-devel curl wget file openssl appmenu-gtk-module \
       libappindicator-gtk3 librsvg xdotool
     ```
3. Build:
   ```
   git clone https://github.com/aman99dex/orbis
   cd orbis
   npm install
   npm run tauri build
   ```

The app ends up in `target/release/` (`orbis.exe` or `orbis`), installers and packages in
`target/release/bundle/`. On Fedora or Arch, if making the AppImage fails, use
`NO_STRIP=true npm run tauri build`.

## Use it

```
orbis                       # open the app (folder: ~/Orbis, or -root DIR, or $ORBIS_ROOT)
orbis mcp                   # MCP server on stdio, for agents
orbis export orbis.zip      # whole Orbis as one zip
orbis import orbis.zip      # merge a zip in; never overwrites (conflicts kept as "name (imported).md")
orbis version
```

## Connect your agents

Every client runs the same command: the Orbis program with the argument `mcp`. Use the full path to it:

| Install | Path |
|---|---|
| Windows installer | `C:\Users\YOU\AppData\Local\Orbis\orbis.exe` |
| Windows portable | wherever you put `orbis-windows-x64.exe` |
| macOS | `/Applications/Orbis.app/Contents/MacOS/orbis` |
| Linux .deb | `/usr/bin/orbis` |
| Linux AppImage | wherever you put the `.AppImage` |

The app's start screen shows the Claude Code command with your real paths. Add `-root DIR` after `mcp` to
use a folder other than `~/Orbis`.

**Claude Code**

```
claude mcp add orbis --scope user -- /usr/bin/orbis mcp
```

**Claude Desktop** (*Settings* → *Developer* → *Edit Config*, then restart) and **Cursor**
(`~/.cursor/mcp.json`) take the same JSON. On Windows write the path with doubled backslashes.

```json
{
  "mcpServers": {
    "orbis": { "command": "/usr/bin/orbis", "args": ["mcp"] }
  }
}
```

**Codex** (`~/.codex/config.toml`). The single quotes keep Windows backslashes as they are.

```toml
[mcp_servers.orbis]
command = '/usr/bin/orbis'
args = ["mcp"]
```

## Agent tools

| Tool | What it does |
|---|---|
| `orbis_search` | Ranked full-text search → cards with the matching line |
| `orbis_list` | Cards by type, tag, project, property or "changed since"; or all tags with counts; or open tasks with due dates |
| `orbis_neighbors` | Backlinks with their line, plus files sharing a tag, project or session |
| `orbis_read` | One file's card + text, or only its outline, one section or a line range (PDFs/images: card + absolute path) |
| `orbis_write` | Create or replace a note/page/artifact with its card |
| `orbis_import` | Copy a PDF, image or any file in with a card |
| `orbis_edit` | Exact-text replacements, replace or insert around one section, tick a task; all apply or none |
| `orbis_append` | Add to the end of a file, or under a heading in Markdown |
| `orbis_update_card` | Change title, summary, tags, project, links or properties, not the body |
| `orbis_move` | Rename or move a file with its card, updating links to it; never overwrites |
| `orbis_delete` | Move a file to the recycle bin |
| `orbis_history` | List a file's saved versions, or restore one |
| `orbis_recall` | Recall facts and past sessions from [Agentic Memory](https://github.com/aman99dex/Agentic_Memory), when it's set up (below) |

Text files are also MCP resources (`orbis://notes/plan.md`), and there are two prompts, *Load context for this
project* and *Save what we learned*. [docs/agent-skill/SKILL.md](docs/agent-skill/SKILL.md) is a ready skill file
that teaches an agent to use Orbis well; *Connect an agent* in the app copies it.

## Agentic Memory (optional)

Orbis holds your files; Agentic Memory remembers facts and past sessions. With it set up, agents get
`orbis_recall` and the app gets a **Memory** view (the briefing a new session starts with, plus recall).

- **Local, no server:** install the `agentic-memory` CLI (Orbis finds it on `PATH`), or point Orbis at a
  checkout: `ORBIS_MEMORY_CMD="uv run --directory /path/to/Agentic_Memory agentic-memory"`. Orbis passes
  the agent's project folder, so project memories come back along with user-wide ones.
- **Server:** `MEMORY_URL`, `MEMORY_API_KEY`, `MEMORY_USER_ID` (default `me`, same as Agentic Memory) →
  `POST /memories:search` and `/memories:context`.

For the app, set the variable as a user environment variable; for agents, put it in the MCP config
(`claude mcp add orbis -e ORBIS_MEMORY_CMD=... -- /usr/bin/orbis mcp`).

## How it stores things

```
~/Orbis/
  notes/  pages/  artifacts/  pdfs/  images/  files/   ← your files, plain and readable
  .orbis/meta/     cards for non-Markdown files (travels in the zip)
  .orbis/history/  earlier versions of changed files (stays on this machine)
  .orbis/index.db  search cache (rebuilt automatically; safe to delete)
```

Every file has a **card**: title, summary, tags, project, who wrote it, session. Markdown keeps it in
frontmatter; everything else in a sidecar JSON. Agents read cards first (10 results ≈ 1k tokens) and open
full files only when needed. The writing agent supplies the summary, so Orbis needs no LLM of its own.

If Orbis or the computer stops in the middle of a save, import or export, an unfinished `.orbis-tmp-…` file can
stay behind. Orbis moves it to the recycle bin after a week, in case it holds text that was never saved.

## Develop

```
npm install
npm run tauri dev                                    # app with hot reload
npm run build:ui && cargo test --workspace           # the app crate needs the built UI
cargo clippy --workspace --all-targets -- -D warnings
node scripts/build-smoke.mjs target/release/orbis    # check a built binary, MCP included
```

Spec and decisions: [SPEC.md](SPEC.md). Task log: [tasks/todo.md](tasks/todo.md).
Releases: `git tag vX.Y.Z && git push origin vX.Y.Z` → [.github/workflows/release.yml](.github/workflows/release.yml)
builds Windows, macOS and Linux, waits for the owner's approval to sign the updates, and publishes the files with
fixed names, so the download links above always point at the newest.

## Related projects

- [Agentic_Memory](https://github.com/aman99dex/Agentic_Memory): long-term memory for AI agents and Claude Code
- [postgres-mcp-raw](https://github.com/aman99dex/postgres-mcp-raw): Postgres MCP server in Go with no SDK
- [Decentralised-P2P-File-Sharing](https://github.com/aman99dex/Decentralised-P2P-File-Sharing): encrypted peer-to-peer file transfer in Go

## License

[MIT](LICENSE).
