<img src="docs/banner.svg" width="100%" alt="Orbis. Notes, pages, PDFs and images in one folder that you and your agents both read.">

# Orbis: a local-first knowledge base for you and your AI coding agents (MCP)

Local-first context for humans and coding agents. One small desktop app keeps your notes, HTML pages,
agent artifacts, PDFs and images in a plain folder, lets you read, edit and present them, shows how they
connect, and lets any MCP-capable agent (Claude Code, Cursor, …) search and write to the same place.
Nothing leaves your machine.

## Download

| Your computer | Download |
|---|---|
| **Windows 10/11** (installer, recommended) | [Orbis-Setup-windows-x64.exe](https://github.com/aman99dex/orbis/releases/latest/download/Orbis-Setup-windows-x64.exe): per-user install, no admin, Start menu + desktop shortcuts, uninstaller |
| **Windows** (portable, no install) | [orbis-windows-x64.exe](https://github.com/aman99dex/orbis/releases/latest/download/orbis-windows-x64.exe) |
| **macOS 11+** (Apple Silicon and Intel) | [Orbis-macos-universal.zip](https://github.com/aman99dex/orbis/releases/latest/download/Orbis-macos-universal.zip): unzip, drag Orbis.app to Applications |

All versions and checksums: [Releases](https://github.com/aman99dex/orbis/releases). The builds aren't code-signed yet, so
the first launch warns you. On Windows click *More info* → *Run anyway*. On macOS right-click Orbis.app → *Open* → *Open*.

## Use it

```
orbis                       # open the app (folder: ~/Orbis, or -root DIR, or $ORBIS_ROOT)
orbis mcp                   # MCP server on stdio, for agents
orbis export orbis.zip      # whole Orbis as one zip
orbis import orbis.zip      # merge a zip in; never overwrites (conflicts kept as "name (imported).md")
```

Connect Claude Code once (the empty screen in the app shows this with your real paths):

```
claude mcp add orbis --scope user -- "C:\path\to\orbis.exe" mcp
```

## How it stores things

```
~/Orbis/
  notes/  pages/  artifacts/  pdfs/  images/  files/   ← your files, plain and readable
  .orbis/meta/   cards for non-Markdown files (travels in the zip)
  .orbis/index.db  search cache (rebuilt automatically; safe to delete)
```

Every file has a **card**: title, summary, tags, project, who wrote it, session. Markdown keeps it in
frontmatter; everything else in a sidecar JSON. Agents read cards first (10 results ≈ 1k tokens) and open
full files only when needed. The writing agent supplies the summary, so Orbis needs no LLM of its own.

## Agent tools

| Tool | What it does |
|---|---|
| `orbis_search` | Ranked full-text search → cards |
| `orbis_list` | Recent cards, filter by type / tag / project |
| `orbis_neighbors` | Linked files and files sharing a tag, project or session |
| `orbis_read` | One file's card + text (PDFs/images: card + absolute path) |
| `orbis_write` | Create or update a note/page/artifact with its card |
| `orbis_import` | Copy a PDF, image or any file in with a card |
| `orbis_recall` | Recall facts and past sessions from [Agentic Memory](https://github.com/aman99dex/Agentic_Memory), when it's set up (below) |

## Agentic Memory (optional)

Orbis holds your files; Agentic Memory remembers facts and past sessions. With it set up, agents get
`orbis_recall` and the app gets a **Memory** view (the briefing a new session starts with, plus recall).

- **Local, no server:** install the `agentic-memory` CLI (Orbis finds it on `PATH`), or point Orbis at a
  checkout: `ORBIS_MEMORY_CMD="uv run --directory C:\path\to\Agentic_Memory agentic-memory"`. Orbis
  passes the agent's project folder, so project memories come back along with user-wide ones.
- **Server:** `MEMORY_URL`, `MEMORY_API_KEY`, `MEMORY_USER_ID` (default `me`, same as Agentic Memory) → `POST /memories:search` and `/memories:context`.

For the app, set the variable as a user environment variable; for agents, put it in the MCP config
(`claude mcp add orbis -e ORBIS_MEMORY_CMD=... -- orbis.exe mcp`).

## The app

Sidebar by type with search (`Ctrl K`), reader for Markdown/HTML/PDF/images/text, editor with autosave
(`Ctrl E`), card panel (what agents see), **Orbit** graph (`Ctrl G`) where the focused file sits in the
centre and each hop is a ring, slides from Markdown split on `---` (`F5`), export/import in the footer.
HTML pages run in a sandbox that can't reach the app.

## Develop

```
go test ./...                       # core + MCP + stdio smoke (builds the binary)
go test -short ./...                # skip the 10k-file scale test and the binary build
wails dev                           # app with hot reload
wails build                         # build/bin/orbis.exe (or Orbis.app on macOS)
ORBIS_BIN=build/bin/orbis.exe go test . -run TestStdioSmoke   # prove the GUI build serves MCP too
```

Spec and decisions: [SPEC.md](SPEC.md). Task log: [tasks/todo.md](tasks/todo.md).
Releases: `git tag vX.Y.Z && git push origin vX.Y.Z` → [.github/workflows/release.yml](.github/workflows/release.yml) builds the Windows installer, portable exe and macOS app, and publishes them with fixed names so the Download links above always point at the newest.

## Related projects

- [Agentic_Memory](https://github.com/aman99dex/Agentic_Memory): long-term memory for AI agents and Claude Code
- [postgres-mcp-raw](https://github.com/aman99dex/postgres-mcp-raw): Postgres MCP server in Go with no SDK
- [Decentralised-P2P-File-Sharing](https://github.com/aman99dex/Decentralised-P2P-File-Sharing): encrypted peer-to-peer file transfer in Go

## License

[MIT](LICENSE).
