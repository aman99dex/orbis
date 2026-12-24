Status: approved by the owner on 2026-12-24, with the three recommendations (no commands from the panel, Antigravity instead of Gemini CLI later, no Claude login button).

**Checked for real before building** (2026-12-24, Windows, adapter 0.119.2, the installed Claude Code, and a pretend model on 127.0.0.1 that keeps asking for edits; the folder's own settings allowed everything, set `bypassPermissions` and had hooks that say yes; the person's settings allowed `Edit`, `Write` and `Bash`):

- With the options under "Locking Claude down": every `Edit` and `Write` asked, also the second one after a yes; a no wrote nothing; the folder's hooks never ran; the model was given only Edit, Glob, Grep, Read and Write (and a placeholder); `Bash` and `PowerShell` calls failed without asking.
- Without them, in the same folder: every edit and a shell command went through with no question. The lock is what does the work, so a check must prove it is sent.
- The session starts in mode `auto`; `session/set_mode` to `default` is needed, as written below. The options offered were `allow_once` and `reject_once`.
- `npm install --omit=optional` works in a folder of its own (43 MB) with `CLAUDE_CODE_EXECUTABLE`. Not tried: `-g`.
- Signed out, `session/prompt` fails with -32000 "Authentication required".
- Not checked: a real model, Orbis's MCP server in the session, Mac and Linux.

# Agent panel (piece 6): one page to approve

**What you'll see**

Nothing until you open it, from the command palette or a button. Then a panel on the right:

```
┌ Claude Code · my-notes ────── New chat  × ┐
│ You     Shorten the intro of plan.md      │
│ Claude  I read plan.md. Here is a cut:    │
│ ┌ Change notes/plan.md ─────────────────┐ │
│ │ - This document aims to describe how  │ │
│ │ + How we ship the gateway.            │ │
│ │ [Accept] [Reject]                     │ │
│ │ □ Always accept in this folder        │ │
│ └───────────────────────────────────────┘ │
│ Ask for a change…                  [Stop] │
└───────────────────────────────────────────┘
```

**How it works**

- Orbis starts a small free helper program, which runs the Claude Code you already have.
- If the helper is missing, Orbis shows the install command and a button. Your click runs it in a terminal tab where you can watch. It needs Node 22.
- The first start in a folder asks for trust.
- You sign in through Claude Code itself. Orbis never asks for a key.
- Claude can search and read your notes through Orbis. What it reads goes to Anthropic, as in the terminal.

**What it promises about writes**

- **Before:** Claude has only two ways to change a file, and both must ask. You see the diff first. Reject means nothing is written.
- **On Accept:** Orbis saves what you were typing and keeps the old version in history. Claude then writes the file, and Orbis checks that the result matches the diff. If the file changed since the diff was shown, it asks again.
- **Always:** changes land at once with today's Keep and Undo bar. You can turn this off.
- **Off limits:** anything outside the folder, and hidden files such as `.orbis` and `.git`.
- **Downloaded folders:** a folder's own Claude settings are ignored, so it can't approve changes for itself.

**What it can't promise:** this is not a locked box. Claude Code writes the file itself, and Orbis relies on it to ask. A bug there, or an add-on you installed in it, could get around the question.

**If something goes wrong**

- **Stop** ends the turn and drops open questions.
- **A crash** says so and offers a new chat. Accepted changes stay.
- **Switching folder or closing Orbis** ends the agent, with a warning if it is working.

**First version**

- *In:* Claude Code, one chat at a time, text, diffs, Accept, Reject, Always, Stop.
- *Out:* commands, web pages, images, saved chats, choosing a model, several chats.

**Order of work**

1. The connection and its safety checks, against a fake agent.
2. The panel.
3. A real test with Claude Code in a temporary folder.
4. Codex, later. It has a real lock: its read-only mode uses the system's sandbox.
5. Google's agent, last.

Steps 1 to 3 are one pull request, roughly 1,000 lines with tests.

**Risks**

- The helper changes almost daily. Orbis will accept only the version we tested, so updates need a small release from us.
- The next version of the shared protocol is in preview. We use the current stable one.
- Anthropic's terms are not clear for apps like this (decision 3).

**Your decisions**

1. **May Claude run commands from the panel?** I recommend no for now. A command can change files without a diff, and the terminal already covers this.
2. **Which Google agent?** Since 18 June 2026, Gemini CLI no longer serves free or personal Google plans, only company licences and paid keys. Personal accounts moved to Antigravity CLI, which speaks the same protocol. I recommend Antigravity instead, unless you have a company licence.
3. **Is it fine to ship this with Claude plan sign-in?** Anthropic says other apps may not offer Claude.ai login without approval, but people may sign in to the unmodified Claude Code themselves. Zed ships a similar setup. I recommend going ahead with no Claude login button in Orbis, and asking Anthropic before you ever charge for it. This is my reading, not legal advice.

---

# Notes for the builder

Nothing was built or run against a live agent. "Source" below means I read it in the code or docs on 2026-12-24.

## Facts and sources

**Protocol**
- v1 is stable. v2 has been in Preview since 2026-11-20 and is not frozen. https://agentclientprotocol.com/announcements/acp-v2-preview.md
- v2 removes `fs/*` and `terminal/*` because few agents used them. Don't build the design on them. https://agentclientprotocol.com/rfds/v2/client-filesystem-terminal-capabilities.md
- "Permission requests are advisory", and ACP does not sandbox the agent. https://agentclientprotocol.com/protocol/v1/security.md
- stdio transport is one JSON-RPC message per line. https://agentclientprotocol.com/protocol/v1/transports.md

**Rust crate `agent-client-protocol`**
- Version 5.10.0 (2026-12-22), Apache-2.0, MSRV 1.88, used by Zed. It reached 1.0 on 2026-06-25, so that is four more major versions in six months.
- It is async on `futures`. Tokio is only a dev dependency, but the examples use it, and subprocess launching is behind a `process` feature.
- **Recommendation:** write the small part ourselves with `serde_json` and threads, as `terminal.rs` and `lsp.rs` do. We need about 10 messages, and it adds no dependency.
- https://crates.io/crates/agent-client-protocol, https://agentclientprotocol.com/libraries/rust.md

**Claude Code adapter: `@agentclientprotocol/claude-agent-acp`**
- Version 0.119.2, Apache-2.0, Node >= 22. The repo is in the `agentclientprotocol` org, author field "Zed Industries". The registry lists Anthropic, Zed and JetBrains as authors.
- The `@zed-industries/claude-code-acp` and `@zed-industries/claude-agent-acp` names are deprecated.
- It depends on `@anthropic-ai/claude-agent-sdk`, which is under Anthropic's own terms. The SDK's optional Windows package is about 330 MB unpacked.
- `--omit=optional` plus `CLAUDE_CODE_EXECUTABLE` reuses the installed Claude Code, minimum 2.1.327.
- The README documents `--omit=optional` for a dedicated directory. **Unconfirmed:** the same with `npm install -g`.
- https://github.com/agentclientprotocol/claude-agent-acp

**Codex adapter: `@agentclientprotocol/codex-acp`**
- Version 2.17.0, Apache-2.0. `CODEX_PATH` reuses an installed Codex, minimum 0.166.0. `@zed-industries/codex-acp` is deprecated.
- Sign-in is ChatGPT in the browser, or an API key from the environment.
- https://github.com/agentclientprotocol/codex-acp and its `docs/permissions.md`, `docs/authentication.md`

**Gemini CLI**
- 0.74.1. `--acp` is the documented flag and `--experimental-acp` is deprecated.
- The README says no free tier or Google AI plans since 2026-06-18.
- https://github.com/google-gemini/gemini-cli, `docs/cli/acp-mode.md`

**Antigravity CLI**
- `agy acp` is an ACP server over stdio. In `default` mode it asks before edits and commands, but the person's own allow rules still skip the question.
- It is proprietary. **Unconfirmed:** whether it uses `fs/write_text_file`.
- https://antigravity.google/docs/ide/extensions/acp.md

**Anthropic's terms**
- https://code.claude.com/docs/en/agent-sdk/overview.md (note under Get started)
- https://code.claude.com/docs/en/legal-and-compliance.md
- Plan usage: a summary I had made of https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan says Agent SDK and third-party app use draws from the plan's normal limits. I did not read the page word for word.

## Who really routes writes through the client

| Agent | Edits through `fs/write_text_file`? | Who stops a write |
|---|---|---|
| Claude Code | No. The adapter has the methods, but I found no caller in `src/v1/acp-agent.ts`. | Claude Code's own rules, set as below |
| Codex | No `writeTextFile` in its source, only in examples and tests | Codex's OS sandbox in `read-only` mode, plus approval |
| Gemini CLI | Yes for edit and write tools inside the root. Not outside it, not in `~/.gemini`, and not for shell commands. | Orbis for the first group |

Advertise `fs: { readTextFile: false, writeTextFile: false }` and `terminal: false`. Consider `fs` only if Gemini CLI is ever added.

## Locking Claude down

Send this in `session/new` under `_meta.claudeCode.options`. The adapter spreads it into the SDK options after its own defaults (source: `acp-agent.ts`, lines 11196 to 11290).

```json
{
  "tools": ["Read", "Glob", "Grep", "Edit", "Write"],
  "disallowedTools": ["mcp__orbis__orbis_write", "mcp__orbis__orbis_edit", "mcp__orbis__orbis_append",
    "mcp__orbis__orbis_update_card", "mcp__orbis__orbis_import", "mcp__orbis__orbis_move",
    "mcp__orbis__orbis_delete", "mcp__orbis__orbis_history"],
  "settingSources": ["user"],
  "strictMcpConfig": true,
  "allowDangerouslySkipPermissions": false,
  "settings": {
    "permissions": { "ask": ["Edit", "Write"] },
    "disableAllHooks": true,
    "disableSkillShellExecution": true
  }
}
```

- **`ask` rules** win over `allow` rules, over a `PreToolUse` hook that allows, and over every permission mode. https://code.claude.com/docs/en/permissions.md, https://code.claude.com/docs/en/agent-sdk/permissions.md
- **The mode must be set.** With no `defaultMode`, the adapter starts in `auto` when available. It ignores `permissionMode` in `_meta`. Send `session/set_mode` with `default`, check the reply, and only then allow a prompt.
- **`settingSources: ["user"]`** skips the folder's `.claude/settings.json` and hooks. It also skips the folder's `CLAUDE.md`, so append one line through `systemPrompt` (if the agent advertises it) telling Claude to read `CLAUDE.md`.
- **`disallowedTools` for Orbis's write tools:** those tools write at once, with no diff first. Blocking them leaves one way to write.
- **`disableAllHooks`** stops a `PermissionRequest` hook from answering for the person. Managed (company) hooks still run. **Unconfirmed:** whether it also turns off the adapter's own SDK hooks. Orbis shouldn't rely on those anyway.
- **Unconfirmed:** what plugin "mods" the person installed can decide.
- **Fail closed.** `_meta` is not part of the protocol, so a new adapter could ignore it silently. Compare `agentInfo.version` with the one tested version and refuse any other, offering the install button.

## Messages needed (v1)

- **Orbis sends:** `initialize`, `session/new`, `session/set_mode`, `session/prompt`, `session/cancel` (a notification).
- **Orbis answers:** `session/request_permission`. Any other request gets `-32601`.
- **Orbis reads `session/update` kinds:** `agent_message_chunk`, `tool_call`, `tool_call_update`, `current_mode_update`. Ignore unknown kinds. If the mode ever leaves `default`, stop the agent.
- **MCP server in `session/new`:** `{ name: "orbis", command: <this exe>, args: ["mcp", "-root", ROOT], env: [] }`. Get the exe as `agents.rs` on `stage/new-agent` does (APPIMAGE first). Share that function rather than copy it.
- **Signed out:** advertise `auth.terminal: false`. On an auth error (`-32000`), say so and offer `run({ words: ["claude"], … })`.

## A permission request, step by step (all in Rust)

1. Accept only `toolCall.name` of `Edit` or `Write`. Orbis's read tools (`orbis_search`, `orbis_read`, `orbis_list`, `orbis_neighbors`) can be answered yes without asking. Reject everything else, including reads outside the folder.
2. Turn `rawInput.file_path` into a folder path with `Vault::rel`, then `resolve`. Any error means reject. `resolve` already refuses hidden names, `.orbis`, and links that lead outside.
3. Build the diff from `rawInput` and the file on disk, not from the agent's `content` or `title`. For `Edit`, apply `old_string`, `new_string` and `replace_all`. For `Write`, use `content`. If it can't be built, reject.
4. Keep the request id, the path, the file's revision and the expected new text. The page sends back only the id and yes or no.
5. The page flushes the editor first. If the flush fails, nothing is answered. If the revision changed, send a fresh diff and ask again.
6. On yes: take `saves` and `v.lock()`, `snapshot`, release both, then answer with the option whose `kind` is `allow_once`. **Never send `allow_always`:** the agent would then own that memory. Orbis keeps "always" itself, in a file beside `trusted.json`; `folders::load` and `folders::trust` already have the right shape.
7. On `completed`, or when the process ends: re-read the file and `reindex`.
   - Accepted by hand and matches: done.
   - Accepted under "always", or doesn't match: `mark_agent`, so the Keep and Undo bar shows. A mismatch also gets a line in the panel. Compare with CRLF and LF treated as equal.
   - `mark_agent` takes the newest version in history as its base, so check that it is still our snapshot.
8. An edit that completes without a question: `mark_agent`, warn, and stop the agent. Take the snapshot when the `tool_call` arrives, so there is something to go back to.

**Unsaved text:** after the write, `vault-changed` reaches `editor.sync()`, which already handles a file that changed under typed text. Typing between Accept and the write ends in the existing conflict bar, so nothing is lost.

**Stopping:** answer open requests with `cancelled`, then send `session/cancel`. If the turn hasn't ended after 10 seconds, end the process. To end it, close stdin (the adapter exits on that), then kill the tree. `lsp.rs` on `stage/lsp` has `kill_tree`; move it to `programs.rs` when both are merged. `open_folder` and window close must call it, next to `Terminals::close_all`.

## Files

**New**
- `src-tauri/src/acp.rs`: process, JSON-RPC, the permission steps, unit tests
- `src-tauri/capabilities/acp.json`: `"windows": ["main"]`
- `frontend/src/lib/AgentPanel.svelte`, `acp.svelte.ts`, `mockAcp.ts`
- `scripts/ui-parts/acp.mjs`, `scripts/logic-parts/acp.mjs`, `scripts/live-parts/acp.mjs`
- `scripts/fake-acp.mjs`: a scripted agent for tests

**A few lines each:** `main.rs`, `gui.rs` (commands, folder switch), `build.rs`, `hostile.html`, `App.svelte` (panel, palette entry, `mayEnd`). `crates/` needs nothing.

**Commands:** `acp_start`, `acp_prompt`, `acp_answer`, `acp_stop`, `acp_always`. `acp_start` goes through `app.trusted()?`. Start with `programs::piped`, setting `CLAUDE_CODE_EXECUTABLE` to `programs::find("claude")` and `CLAUDE_AGENT_ACP_PROTOCOL=v1`.

**Install button:** `run({ words: ["npm", "install", "-g", "--omit=optional", "@agentclientprotocol/claude-agent-acp@0.119.2"], … })`. Show the full command first. Never use `npx -y`, which downloads without showing it.

**Showing agent text:** treat it as hostile. Raw HTML off, no remote images, no Mermaid or other active rendering, links only on click through `open_external`. Show hidden and right-to-left characters in paths and diffs. Reuse `diffLines` from `changes.ts`.

## Tests

- **Rust, with the fake agent:**
  - Rejected paths: `../x`, `.orbis/x`, `.git/hooks/x`, another drive, a link leading outside.
  - An unknown tool is rejected, and `allow_always` is never sent.
  - A stale revision asks again. The old version is in history after a yes.
  - An untrusted folder starts nothing. A wrong adapter version is refused.
  - A crash in the middle of a question, cancel with a question open, and a line that isn't JSON.
- **UI part:** hidden at first, diff shown, Accept, Reject, Always and turning it off, Stop, typing in the editor while a diff waits, a missing adapter, signed out, agent text containing `<script>` and `<img>`.
- **hostile.html:** all five commands, by both routes.
- **Live, by the orchestrator:** needs a signed-in Claude Code and spends plan usage. Use a temporary folder with a hostile `.claude/settings.json` that allows `Edit`, sets `bypassPermissions` and adds a `PermissionRequest` hook. Confirm that:
  - Orbis still asks, and the hook never runs.
  - Claude's real tool list has no Bash. `emitRawSDKMessages` can show the SDK's start message.
  - No processes are left after a stop.

## Codex, when its turn comes

- Set `INITIAL_AGENT_MODE=read-only`. Its built-in default is `agent`, where another model reviews instead of the person.
- Its approval request carries no diff. The diff is in the earlier `tool_call` with the same id, one piece per hunk, and too-large ones are left out. No diff means reject.
- In read-only mode, commands can run without asking, but the sandbox stops them from writing. An approved command may run outside it, so reject `execute` requests to keep the same promise.
- On Windows the sandbox has three forms of different strength. Test on this PC before promising anything. https://learn.chatgpt.com/docs/windows/windows-sandbox.md
