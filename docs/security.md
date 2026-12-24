# What can start a program

Opening a file never runs it. Notes and HTML pages can't use the terminal, Run, Git, agents, code help
or updates.

## Asking about a folder

The first time Orbis is about to run something for a folder, it asks whether you trust the files in
it. Say no and nothing starts; it asks again next time. Say yes and it doesn't ask again for that
folder, even when the files in it change. The answer is kept with the app's settings, not in the
folder. What then runs can do anything you can do on your computer.

A plain terminal tab is your own shell and doesn't ask: what you type there runs.

## What starts one, after that

- **Run:** your press of the button or the palette entry. A folder's files can't choose the command,
  but what they contain decides what the program does. `cargo run`, for one, also runs build scripts.
- **New agent:** your choice from the menu. The agent then works as it does in any terminal, under its
  own settings, the folder's included. What it reads is sent to the company that makes it, and files
  it edits directly aren't marked for undo.
- **Git:** the Git pane. While it is open it looks again when files change or you come back to the
  window. A repository's own settings can make git run programs; looking switches off hooks, the file
  monitor and diff programs, but not clean filters (git-crypt, Git LFS). A commit or a switch is your
  click, and runs your hooks, filters and signing. In a partial clone, git downloads the
  files it needs.
- **Code help:** your press of *Turn on code help* under a code file, each time the app starts. It runs
  a language server you installed, for that one language, until you turn it off, close the folder or
  leave no such file open for five minutes. Servers read the whole folder, and many run its build
  scripts. A project can also choose the server itself: rustup's rust-analyzer is the one
  `rust-toolchain.toml` names. Edits a server asks for are refused.
- **Project scripts:** your click on one. Listing them only reads files.
- **Ask Claude:** your first message. See below.

## The preview

It opens only addresses on this computer, when you ask; an address printed in the terminal is only
offered. The page is sealed: it can't reach Orbis, open windows or downloads, or keep cookies or
storage. Its scripts do run, and it can still use the network. HTML pages in your folder can't open such
an address inside Orbis. A link in a PDF can ask for one, so the server gets a request, but the page is
never shown. Some development servers refuse a sealed page; **Open in browser** is outside the seal.

## Ask Claude

Your messages, and what Claude reads to answer them, go to Anthropic, as with Claude Code in a
terminal. That can be any file in the folder, hidden ones included, except the old
versions Orbis keeps in `.orbis`.

The panel gives Claude no way to run commands. Each change is shown first and written only when you
accept it, unless you tick **Always accept in this folder**. The folder's own Claude settings and
hooks are ignored. Yours still apply, but whatever they allow, Claude gets a no for files outside the
folder.

This isn't a locked box: Claude Code writes the file itself, and Orbis relies on it to ask. If it
changes a file without asking, Orbis ends it and tells you, after the fact.

## Updates

Builds with a signing key ask GitHub for a newer version once a day, by default. To stop that: palette,
*Check for updates automatically*. Nothing is installed without your click, and only a file signed
with that key is accepted. [More](updates.md).

## Agents over MCP

An agent connected over MCP can't open a terminal or press Run. It can write files, so read what it
wrote before you run it. If Agentic Memory is set up, `orbis_recall` runs its command.

## What Orbis starts for itself

A copy of itself to read the text of PDFs. On macOS and Linux, your login shell, from your home
folder, to learn your `PATH`. With Agentic Memory set up, the **Memory** view runs its command.
