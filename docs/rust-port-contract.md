# Rust port: shared contract

Orbis moves from Go + Wails to Rust + Tauri 2. The Go code (`main.go`, `gui.go`, `internal/`) is the
reference for behaviour and is deleted at the end. Vault format and `orbis mcp` stay compatible.

## Ownership (one writer per path)

| Part | Paths |
|---|---|
| vault (done) | `crates/vault/` |
| index | `crates/index/` |
| mcp | `crates/mcp/` |
| portable + release | `crates/portable/`, `.github/`, `README.md`, `scripts/build-*` |
| shell | `src-tauri/`, root `Cargo.toml` `members` |
| frontend | `frontend/`, root `package.json` + lockfile, `scripts/ui-check.mjs` |

Public signatures in the crates' `lib.rs` are fixed. If one can't work, report it; don't change it.

## Commands (`invoke(name, args)`, camelCase args; errors reject with a string)

| Command | Args | Returns |
|---|---|---|
| `root` | | string |
| `cards` | | Card[] |
| `search` | `q` | Card[] (limit 50) |
| `open_doc` | `path` | `{card, content, text, size, revision}`; `content` is the raw file incl. frontmatter, empty for binaries and text > 8 MiB (then `text` is false) |
| `save_content` | `path, content, revision` | new revision. Rejects with a message starting `CONFLICT` if the file's revision is no longer `revision` |
| `save_card` | `card` | new revision |
| `trash` | `path` | boolean; native confirm first, then recycle bin |
| `import_files` | | string[] (native picker) |
| `neighbors` | `path, depth` | `{cards, edges}` |
| `graph` | | `{nodes, edges}` |
| `history` | `path` | string[] version ids, newest first |
| `restore` | `path, id` | null |
| `open_external` | `url` | null; http/https only |
| `agent_command` | | string |
| `export_zip` | | string, "" if cancelled |
| `import_zip` | | `{added, unchanged, renamed}` or null |
| `memory_mode` | | `"local"`, `"server"` or `""` |
| `memory_context` | | string |
| `recall` | `q` | string |
| `set_fullscreen` | `on` | null |

Added for the redesign (docs/design/mockup.src.html):

| Command | Args | Returns |
|---|---|---|
| `folder_info` | | `{root, name, recent: [{path, name}]}` (recent excludes the open one) |
| `open_folder` | `path` or null for a native picker | root, or null if cancelled. Opens it in this window; the UI reloads itself |
| `reveal` | `path` or null for the root | null; shows it in Explorer/Finder/files |
| `set_title` | `path, title` | null; changes nothing else in the card |
| `folders` | | string[] of every folder, empty ones included |
| `create_folder` | `path` | null |
| `create` | `kind, title, folder` (null = default place) | path |
| `rename` | `path, to` | `{path, updated, failed}`; links to the file in other notes are rewritten |
| `rows` | `folder` ("" = all) | `{path, title, updated, props}[]` of notes |
| `set_property` | `path, key, value` (null removes) | null; only that frontmatter key changes |
| `references` | `path` | `{linked, mentions}`, each `{path, line}[]` |
| `create_text` | `path, content` | null; `.md` and `.view.json` only, never overwrites |
| `set_block_external` | `on` | null; vault pages may load nothing from outside |
| `import_paths` | `paths` (absolute, from drag and drop) | string[] |
| `version_content` | `path, id` | string |
| `agent_changes` | | AgentChange[] newest first: `{path, by, at, base, revision}`, base null = the agent created it |
| `keep_change` | `path` | null |
| `undo_change` | `path` | boolean: false if the file went to the recycle bin |

Event `vault-changed`, payload string[] of paths ([] = everything may have changed).

## Files

Vault files are served by the custom scheme `vault` (Windows `http://vault.localhost/<path>`, elsewhere
`vault://localhost/<path>`). Each path segment is percent-encoded on its own, so relative links inside HTML work. HTML and SVG responses carry
`Content-Security-Policy: sandbox allow-scripts allow-popups allow-forms allow-modals`, and `X-Content-Type-Options: nosniff`.
Range requests are supported. A page served from here must never be able to call a command.

## Rules

- Smallest code that works; match the style of `crates/vault`. No abstractions for later.
- Never touch the real `~/Orbis`; tests use temp folders.
- Don't commit, push or switch branches. Don't edit another owner's paths.
- Use your own build cache: `CARGO_TARGET_DIR=target-<part>`.
