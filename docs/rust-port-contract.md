# UI and shell contract

What the UI, the shell and the file scheme agree on.

## Commands (`invoke(name, args)`, camelCase args; errors reject with a string)

| Command | Args | Returns |
|---|---|---|
| `root` | | string |
| `cards` | | Card[] |
| `search` | `q` | Card[] (limit 50) |
| `open_doc` | `path` | `{card, content, text, why, size, revision}`; `content` is the raw file incl. frontmatter, empty if it can't be shown as text (then `text` is false and `why` is `big` (over 8 MiB), `utf16`, `encoding` (not UTF-8) or `binary`) |
| `save_content` | `path, content, revision` | new revision. Rejects with a message starting `CONFLICT` if the file's revision is no longer `revision` |
| `save_image` | the image's bytes as the raw request body | path of the new file in `images/`; PNG, JPEG, GIF, WebP, AVIF or BMP by content, up to 20 MB |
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
| `bring_preview` | `kind`: `"notion"` or `"folder"` (native picker) | `{folder, pages, databases, files, skipped: [{name, reason}]}` or null; writes nothing |
| `bring_import` | | the same, after copying what was previewed into the new folder `folder` |
| `memory_mode` | | `"local"`, `"server"` or `""` |
| `memory_context` | | string |
| `recall` | `q` | string |
| `set_fullscreen` | `on` | null |
| `presenter` | `open, anyway` | bool: a second window for the talk is open. With two screens the main window goes full screen on the other one; with one, nothing opens unless `anyway`. It has no permissions and no vault files |
| `export_html` | `name, html` | path written (native save dialog), "" if cancelled |

Added for the redesign (docs/design/mockup.src.html):

| Command | Args | Returns |
|---|---|---|
| `folder_info` | | `{root, name, recent: [{path, name}]}` (recent excludes the open one) |
| `open_folder` | `path` or null for a native picker | root, or null if cancelled. Opens it in this window; the UI reloads itself |
| `reveal` | `path` or null for the root | null; shows it in Explorer/Finder/files |
| `set_title` | `path, title` | null; changes nothing else in the card |
| `folders` | | string[] of every folder, empty ones included |
| `create_folder` | `path` | null |
| `rename_folder` | `path`, `to` | `{path, updated, failed}` like `rename` |
| `trash_folder` | `path` | whether it was moved to the recycle bin (asks first) |
| `create` | `kind, title, folder` (null = default place) | path |
| `save_export` | `path, ext` (png or svg), `data` (bytes) | new path, next to `path` |
| `rename` | `path, to` | `{path, updated, failed}`; links to the file in other notes are rewritten |
| `rows` | `folder` ("" = all) | `{path, title, updated, props}[]` of notes |
| `set_property` | `path, key, value` (null removes) | null; only that frontmatter key changes |
| `references` | `path` | `{linked, mentions}`, each `{path, line}[]` |
| `create_text` | `path, content` | null; `.md` and `.view.json` only, never overwrites |
| `set_capture_shortcut` | `shortcut` ("" = off) | null; rejects with why quick capture can't be on (taken, no display support) |
| `capture_append` | `text` | null; adds `- HH:MM text` to today's daily note, then closes the box. Capture window only |
| `capture_close` | | null; capture window only |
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

## PDF text

The index runs `orbis pdf-text FILE` as a child (killed after 10 s, files over 20 MB skipped), so a broken PDF
can't take the app down. No OCR. Cached by size and date like every other file.

## Find, tags and tasks

`find(query, with)`, `tags()` and `tasks()` scan notes (and `.txt` for find) on disk, capped by size, count and time.
`replace(query, with, picks)`, `undo_rewrite(files)`, `retag(from, to)` and `set_task(path, line, expected, done)`
are exact text edits under the folder lock with a snapshot first. A file whose revision changed since the preview,
or that isn't UTF-8, is skipped and named. `query` is `{text, case, word, regex}`; lines are 0-based.
