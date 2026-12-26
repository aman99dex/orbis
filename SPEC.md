# Spec: Orbis

Status: **approved 2026-11-04** (defaults taken for open questions — see bottom). Intent: [docs/intent/orbis.md](docs/intent/orbis.md).

## Objective

A local-only desktop app that keeps context (MD, HTML, artifacts, PDFs, images) in one plain folder,
lets humans view/edit/present it, and lets any coding agent read and write it over MCP — with a cheap
"node card" layer so agents fetch summaries before full files.

User stories:
- As a human, I open Orbis and browse/search/edit everything in `~/Orbis/`, see it as a graph, present an MD file as slides.
- As an agent (Claude Code), after `claude mcp add orbis -- orbis mcp`, I can save a note with a summary and later find it by search in ~1–2k tokens instead of reading whole files.
- As a human moving PCs, I export a zip, import it on the other machine, and everything (cards, links, graph) is back.

## Capability map

| Module id | Responsibility | Depends on |
|---|---|---|
| `vault` | Folder layout, file CRUD, frontmatter + sidecar cards, path safety, file watcher | — |
| `index` | SQLite cache: cards, FTS5 search, links, tags; rebuildable from `vault` | vault |
| `mcp` | `orbis mcp` stdio server exposing search/read/write/neighbors/list/import | index, vault |
| `ui-shell` | App window: sidebar tree, search, viewers (md/html/pdf/image/text), MD/HTML editor | index, vault |
| `graph` | Graph view, filters, focus N hops | index, ui-shell |
| `slides` | Present MD as slides (themes, laser, pen, speaker notes, second-screen presenter window), HTML full-screen, PDF and HTML export | ui-shell |
| `writing` | Live formatting, `/` menu, tables, maths, diagrams, code colours, side by side, daily notes, templates | ui-shell |
| `drawing` | Excalidraw files (`.excalidraw`, Obsidian's `.excalidraw.md`), shown inside notes | ui-shell |
| `views` | `.view.json` files: table, board and calendar over notes' properties; Tags and Tasks pages | index, ui-shell |
| `find` | Find and replace in all notes and code with preview and undo; rename and merge tags | vault |
| `capture` | Small window from a global shortcut that adds a line to today's note | ui-shell |
| `portability` | Zip export/import, reindex after import; bring in a Notion export or a folder of notes | vault, index |
| `memory-bridge` | Optional forward to Agentic_Memory (`orbis_recall`) when configured | mcp |
| `release` | CI builds: Windows installer + `.exe`, macOS universal `.app`/`.dmg`, Linux AppImage + `.deb` | all |

Build order: `vault → index → mcp` (dogfood with Claude Code from here) `→ ui-shell → graph, slides, portability → memory-bridge → release`.

## Tech stack

| Layer | Choice | Why |
|---|---|---|
| App shell | **Tauri 2** (Rust + system webview: WebView2 / WKWebView / WebKitGTK) | Small binary, low memory, Windows + macOS + Linux from one codebase |
| Language | Rust (edition 2024), workspace of small crates | |
| Index | `rusqlite` with bundled SQLite (FTS5) | |
| MCP | `rmcp` | Official SDK, stdio transport |
| Watcher | `notify` | |
| Frontend | Svelte 5 + TypeScript + Vite | Compiles small |
| Editor | CodeMirror 6 | MD + HTML modes |
| MD render | markdown-it, KaTeX (maths), Mermaid (diagrams) | Loaded only when a note needs them |
| Drawing | Excalidraw (React) | Loaded only when a drawing is open |
| Graph | sigma.js + graphology (WebGL) | Stays smooth at 10k nodes |
| PDF / images | Native webview; pdf.js on Linux, where the webview has no viewer | |

## Storage layout

```
~/Orbis/                      (configurable root)
  notes/      *.md            cards in YAML frontmatter
  pages/      *.html          human/agent-authored pages
  artifacts/  *.html *.svg *.json *.csv ...   agent outputs
  pdfs/       *.pdf
  images/     *.png *.jpg *.svg *.webp
  files/      anything else
  .orbis/meta/<relpath>.json  cards for non-MD files (included in zip)
  .orbis/index.db             SQLite cache (excluded from zip, rebuilt on demand)
  .orbis/history/<relpath>/   earlier versions of a file, for undo and restore
  .orbis/agent/<relpath>.json agent changes waiting for review
  .orbis/rename.json          the rename going on, to finish it if it is cut short
```

Subfolders inside each type folder are free-form. Grouping across types uses the `project:` field.

Node card (MD frontmatter, or sidecar JSON with the same keys):

```yaml
---
title: COL-131 gateway rollout
summary: Order of work for putting Collections behind the gateway; blocked on FE #9.
tags: [collections, gateway]
project: col-131
links: [pages/col-131-arch.html]
created_by: claude-code      # or "human"
session: 2026-11-04-a1        # files written in one agent session share it → graph edge
---
```

Missing summary → first ~200 chars of text (MD/HTML) or filename (binary).
Links are also parsed from `[[wikilinks]]`, MD links and HTML `<a href>` to vault paths.

## MCP tools

| Tool | Input | Returns |
|---|---|---|
| `orbis_search` | `query`, `type?`, `tag?`, `project?`, `limit=10` | cards (path, type, title, summary, tags, updated) |
| `orbis_read` | `path`, `max_chars?` | text content; for PDF/image: card + absolute path |
| `orbis_write` | `type`, `title`, `content`, `summary`, `tags?`, `project?`, `path?`, `session?` | path written |
| `orbis_edit` | exact text, a section by heading, or a task; `revision?` | new revision |
| `orbis_append` | `path`, text, `heading?` | new revision |
| `orbis_update_card` | card fields and note properties | new revision |
| `orbis_import` | `src_path`, `summary`, `tags?`, `project?` | path (copies a PDF/image/any file in) |
| `orbis_neighbors` | `path`, `depth=1` | backlinks with their line, cards + edges |
| `orbis_list` | `type?`, `tag?`, `project?`, `since?`, a property, or `show: tags/tasks` | cards, most recent first |
| `orbis_move` | `path`, `new_path` | new path, notes whose links were updated |
| `orbis_delete` | `path` | goes to the recycle bin; files still linking to it |
| `orbis_history` | `path`, `version?`, `restore?` | saved versions |
| `orbis_recall` | `query` | only registered when memory-bridge is configured |

`orbis mcp` runs headless (no window), so agents work even when the app is closed. GUI and MCP processes share the folder; each watches it and updates the SQLite cache (WAL mode).

## Commands

```
Dev:     npm run tauri dev
Build:   npm run tauri build
Test:    npm run build:ui && cargo test --workspace
Lint:    cargo clippy --workspace --all-targets -- -D warnings; npm run check
UI:      node scripts/ui-check.mjs        # real input against an in-memory vault
Live:    node scripts/live-check.mjs EXE  # real Windows app + real MCP clients, temp folders
MCP:     orbis mcp                        # stdio server
```

## Project structure

```
crates/vault/     → layout, CRUD, cards, versions, agent changes, path safety, folder lock
crates/index/     → SQLite schema, indexing, search, graph queries, watcher
crates/mcp/       → MCP tool handlers, Agentic Memory bridge
crates/portable/  → zip export/import
src-tauri/        → entry: `orbis` (window) | `orbis mcp` | `orbis export|import`; commands, file scheme
frontend/src/     → Svelte UI
scripts/          → interface, live and build checks
docs/rust-port-contract.md → commands between the UI and the shell
```

## Testing strategy

- `cargo test` on core logic: vault (path safety, cards), index (search, links, rebuild), portable (zip roundtrip), mcpserver (each tool against a temp vault).
- One stdio smoke test: spawn `orbis mcp`, call `orbis_write` then `orbis_search`.
- UI: `scripts/ui-check.mjs` and `scripts/live-check.mjs` drive it with real mouse and keyboard input.
- Tests use temporary vaults — never the real `~/Orbis`.

## Boundaries

- **Always:** keep files the source of truth (index is disposable); validate every agent-supplied path stays in the vault; make no network calls from the app shell except the signed update check (docs/updates.md), which can be turned off; run `cargo test --workspace` before commits.
- **Ask first:** new dependencies beyond the table above; code signing / notarization setup; changing the storage layout or card keys after v1.
- **Never:** send the person's files or words anywhere, unless they start a tool that does and are told so (an agent, Ask Claude); delete user files without explicit action; let HTML pages call app commands (sandboxed iframe, no same-origin); add Claude attribution to commits.

## Success criteria

1. Windows `.exe` and macOS `.app` each ≤ 25 MB; run with nothing else installed (WebView2 is built into Windows 11).
2. ~~Idle memory ≤ 250 MB~~ dropped (decision 7); Orbis's own process stays lean (measured 57 MB). Warm start to usable ≤ 1.5 s.
3. Initial index of 10,000 files ≤ 10 s; `orbis_search` p95 ≤ 50 ms.
4. `orbis_search` with 10 results ≤ 1,500 tokens.
5. Claude Code writes a note via MCP → it appears in the open app within 1 s.
6. Zip export on one machine → import on another → identical file hashes; search and graph work after reindex.
7. Every file type renders: MD, HTML, PDF, PNG/JPG/SVG/WebP, plain text/JSON/CSV.
8. MD file presents as slides (`---` separators, arrow keys, Esc to exit).
9. Graph shows all file types; focusing a node shows only nodes within N hops.

## Risks

- **macOS and Linux windows** are built and unit-tested on GitHub but not yet used by hand; unsigned apps show a Gatekeeper warning until signing is set up.
- **Two processes, one SQLite file:** WAL + short transactions; if contention shows up, the MCP process becomes read-only and writes files only (watcher indexes them).

## Decisions (resolved 2026-11-04)

1. ~~Wails (Go) over Tauri (Rust)~~ replaced by decision 10.
2. **Type-first layout** (`notes/ pages/ …`), `project:` field groups across types.
3. **External loads in HTML pages allowed** by default; a setting blocks them.
4. **Unsigned v1** builds; signing later.
5. **Graph hubs:** tags, projects and sessions are hub nodes (file → #tag), not pairwise edges, so a popular tag never creates N² edges. Neighbors treats file→hub→file as one hop and skips hubs with > 50 members.
6. ~~Added `gopkg.in/yaml.v3` for frontmatter~~ `serde_yaml_ng` since the Rust version.
7. **GPU stays on** (2026-11-06, Aman: "I don't care for size, I want it to work well"). WebView2's GPU process costs ~95 MB (total ~260 MB idle at 1k files); turning it off reached 187 MB but forces software WebGL for the orbit graph.
8. **Personal repo:** `github.com/aman99dex/orbis` (not the neofloai org).
9. **Agentic Memory works locally** (2026-11-06, Aman): besides `MEMORY_URL`, Orbis runs the `agentic-memory` CLI (PATH or `ORBIS_MEMORY_CMD`) so no server is needed; agents pass their project folder, the app shows a Memory view (briefing + recall).
10. **Rewritten in Rust with Tauri** (2026-12-23, replaces decision 1): Linux builds, a smaller trusted core and file locking shared by the app and agents. Folder format and MCP tools stayed compatible.
11. **Agent edits are marked, not blocked:** an agent's change is live at once and shows as a change to keep or undo; any later edit by a person accepts it.
12. **Any folder can be opened** (an Obsidian vault, a repo's docs). Orbis adds its standard folders only to an empty one.
