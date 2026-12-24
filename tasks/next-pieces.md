# Next pieces: who owns what

Pieces 2 to 9 are built side by side, one branch each. This page keeps them from colliding. If you
need a change in a file you don't own, don't make it: describe it in your report.

## Safety rules, no exceptions

- Nothing runs because a file was opened. Running always needs the person's click.
- The first program in a folder asks whether the folder is trusted. Rust checks it (`App::trusted`), the page only asks.
- HTML pages and notes can't reach the terminal, Run, git or agents. Every new command goes into `src-tauri/tests/hostile.html`.
- Agents over MCP can't open a terminal or press Run. `crates/mcp` gets nothing new.
- An agent's edits show as a diff to accept or reject.
- New panels stay hidden until opened. Orbis is a notes app first.
- File names, note text, package.json, git output: all of it may come from someone hostile. Never build a
  command line out of it, never put it in the page as HTML.

## The shared hooks

- `frontend/src/lib/jobs.ts`: `run({ words, title, slot?, env? })` saves what is typed, asks for trust, and
  starts one program (no shell, so no quoting) in a terminal tab. It gives back `{ code, text }`, or null if it
  never ran. `trust()` asks for trust and starts nothing. Call them only from a click or a key.
- `api.programs(names)`: which programs are installed. `api.call` is for your own `lib/NAME.ts`.
- Rust, `src-tauri/src/programs.rs`: `find` (never a program lying in the open folder), `piped` (a program
  to talk to over pipes: git, a language server), `check_args`, `env`. `app.trusted()?` gives the folder or refuses.
- Browser mock: `window.__mock.trusted`, `.programs` (what is installed) and `.ran` (what was started).
  In the mock a word with "serve" in it runs until Ctrl+C and one with "fail" ends with code 1.
- Icons `run`, `agent`, `git` and `split` exist.

A new command `foo_bar` needs four lines: `gui.rs` (`commands()`) and `build.rs` under your piece's comment,
`src-tauri/capabilities/NAME.json` (copy the shape of `capture.json`, `"windows": ["main"]`,
`allow-foo-bar`), and `hostile.html` under your piece's comment. In `main.rs` add `mod NAME;`.

## Wave 1

| Piece | Branch | Owns |
|---|---|---|
| 2 Run code | `stage/run` | `RunButton.svelte`, `run.svelte.ts`, `mockRun.ts`, `Viewer.svelte`, `Editor.svelte`, `noteView.ts`, `enhance.ts`, `live.ts`, `blocks.ts`, `prose.css`, `src/run.rs` |
| 3 New agent | `stage/new-agent` | `AgentMenu.svelte`, `agents.svelte.ts`, `mockAgents.ts`, `src/agents.rs` |
| 4 Split view | `stage/split` | `App.svelte`, `Terminals.svelte`, `term.ts`, `Titlebar.svelte`, new `Split*.svelte`, `split.ts` |
| 5 Git | `stage/git` | `Git.svelte`, new `Git*.svelte`, `git.ts`, `mockGit.ts`, `Sidebar.svelte`, `src/git.rs` |

Everyone also owns their own `scripts/ui-parts/NAME.mjs`, `scripts/logic-parts/NAME.mjs`,
`scripts/live-parts/NAME.mjs` and `capabilities/NAME.json`, plus their lines in `main.rs`, `gui.rs`, `build.rs` and `hostile.html`.

Nobody but the orchestrator touches: `api.ts`, `mock.ts`, `jobs.ts`, `Trust.svelte`, `Icon.svelte`, `Shortcuts.svelte`,
`programs.rs`, `terminal.rs`, `folders.rs`, the rest of `gui.rs`, `capabilities/main.json`, `tauri.conf.json`,
`package.json`, the lock files, `README.md`, `.github/`, `crates/`.

## Checks

- `npm run check`: no errors, and no new warnings.
- `ONLY=NAME JOBS=1 node scripts/ui-check.mjs SHOTS/NAME`: your part, with real clicks and keys, against the mock. Look at the screenshots.
- `node scripts/ui-logic-check.mjs` for pure logic.
- `scripts/live-parts/NAME.mjs` is the same for the real app; only the orchestrator runs it.
- Rust: write the tests, never run cargo here (this computer has too little memory for more than one build).

## Wave 2, started beside wave 1

Cut from the groundwork, so wave 1 isn't in these branches yet. Files wave 1 owns may only get the few
lines that hook a piece in, each named in the report.

| Piece | Branch | Owns |
|---|---|---|
| 6 Agent panel | `stage/acp` | `AgentPanel.svelte`, `acp.svelte.ts`, `mockAcp.ts`, `src/acp.rs`, `scripts/fake-acp.mjs`; design in `agent-panel.md` |
| 7 Smart code editing | `stage/lsp` | `lsp.ts`, `mockLsp.ts`, `src/lsp.rs`, its lines in `Editor.svelte`, `package.json` |
| 8 Tasks and preview | `stage/tasks` | `Project*.svelte`, `Preview*.svelte`, `project.ts`, `mockProject.ts`, `src/project.rs` |
| 9 Updates | `stage/updates` | `Update*.svelte`, `update.ts`, `mockUpdate.ts`, `src/update.rs`, `tauri.conf.json`, `src-tauri/Cargo.toml`, `release.yml` |
