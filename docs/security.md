# What can start a program

Opening a file never runs it. Notes and HTML pages can't use the terminal, Run, Git, code help or agents.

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

## Agents over MCP

An agent connected over MCP can't open a terminal or press Run. It can write files, so read what it
wrote before you run it. If Agentic Memory is set up, `orbis_recall` runs its command.

## What Orbis starts for itself

A copy of itself to read the text of PDFs. On macOS and Linux, your login shell, from your home
folder, to learn your `PATH`. With Agentic Memory set up, the **Memory** view runs its command.
