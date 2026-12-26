// Every call into the Rust shell (docs/rust-port-contract.md). In a plain browser
// during development the same calls go to the in-memory mock instead.
import { Channel, invoke, convertFileSrc, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'

export type Card = {
  path: string; type: string; title: string; summary: string
  tags?: string[]; aliases?: string[]; project?: string; links?: string[]; created_by?: string; session?: string
  updated: string
}
export type Value = string | number | boolean | (string | number | boolean)[]
export type Props = Record<string, any>
export type Doc = { card: Card; content: string; text: boolean; why?: Why | null; size: number; revision: string; props?: Props }
/** Why a file's text can't be shown (`as_text` in src-tauri/src/gui.rs). */
export type Why = 'big' | 'utf16' | 'encoding' | 'binary'
export type PropRow = { path: string; title: string; updated: number; props: Props }
export type Reference = { path: string; line: string }
export type Edge = { from: string; to: string; kind: string }
export type GNode = { id: string; label: string; kind: string; agent?: boolean }
export type Hood = { cards: Card[]; edges: Edge[] }
export type GraphData = { nodes: GNode[]; edges: Edge[] }
export type ImportResult = { added: number; unchanged: number; renamed: string[]; skipped?: string[] }

export type FolderInfo = { root: string; name: string; recent: { path: string; name: string }[] }
/** An agent's change nobody has accepted yet; base is null when the agent created the file. */
export type AgentChange = { path: string; by: string; at: string; base: string | null; revision: string }

let mock: typeof import('./mock') | null = null
/** Await once before mounting the app. */
export const ready: Promise<unknown> = import.meta.env.DEV && !isTauri()
  ? import('./mock').then((m) => (mock = m))
  : Promise.resolve()

/** The other files that call Rust (run.ts, git.ts…) go through this one too. */
export function call<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  return (mock ? mock.invoke(cmd, args) : invoke(cmd, args)) as Promise<T>
}

export const root = () => call<string>('root')
export const cards = () => call<Card[]>('cards')
export const search = (q: string) => call<Card[]>('search', { q })
/** The same in words, and what to do about it. */
export const WHY: Record<Why, [string, string]> = {
  big: ['It is over 8 MB, the most Orbis can open as text.', 'Open it in another app, or split it into smaller files.'],
  utf16: ['It is saved as UTF-16, which old Notepad calls “Unicode”. Orbis opens UTF-8 text.', 'Open it in Notepad or another text editor and save it again with the encoding UTF-8.'],
  encoding: ['It isn’t saved as UTF-8, the only kind of text Orbis opens.', 'If it is text, open it in a text editor and save it again with the encoding UTF-8.'],
  binary: ['It isn’t text inside.', 'Open it from your computer with the app you normally use.'],
}
export const openDoc = (path: string) => call<Doc>('open_doc', { path })
export const saveContent = (path: string, content: string, revision: string) => call<string>('save_content', { path, content, revision })
/** Saves a pasted or dropped image in the folder; resolves to its path. The bytes go raw, not as JSON. */
export const saveImage = (bytes: Uint8Array) => (mock ? mock.invoke('save_image', { bytes }) : invoke('save_image', bytes)) as Promise<string>
export const saveCard = (card: Card) => call<string>('save_card', { card })
/** Changes only the title, so the rest of the card stays as it is on disk. */
export const setTitle = (path: string, title: string) => call<null>('set_title', { path, title })
export const create = (kind: string, title: string, folder: string | null = null) => call<string>('create', { kind, title, folder })
export const folderInfo = () => call<FolderInfo>('folder_info')
/** null path shows the native picker. Resolves to null if cancelled; otherwise reload the UI. */
export const openFolder = (path: string | null) => call<string | null>('open_folder', { path })
export const reveal = (path: string | null) => call<null>('reveal', { path })
export const folders = () => call<string[]>('folders')
/** Writes a new file next to the drawing at `path` and returns its path. Never overwrites. */
export const saveExport = async (path: string, ext: 'png' | 'svg', blob: Blob) =>
  call<string>('save_export', { path, ext, data: Array.from(new Uint8Array(await blob.arrayBuffer())) })
export const createFolder = (path: string) => call<null>('create_folder', { path })
/** `failed`: notes whose links couldn't be updated. `left`: moved files whose card or versions stayed behind. */
export interface Moved { path: string; updated: string[]; failed: string[]; left: string[] }
const moved = (r: Moved) => {
  if (r.updated.length || r.failed.length || r.left.length) window.dispatchEvent(new CustomEvent('orbis:links', { detail: r }))
  return r.path
}
/** Renames, and rewrites links to the file; how many files changed is announced as `orbis:links`. */
export async function rename(path: string, to: string): Promise<string> {
  return moved(await call<Moved>('rename', { path, to }))
}
export async function renameFolder(path: string, to: string): Promise<string> {
  return moved(await call<Moved>('rename_folder', { path, to }))
}
export const trashFolder = (path: string) => call<boolean>('trash_folder', { path })
export const rows = (folder: string) => call<PropRow[]>('rows', { folder })
export const setProperty = (path: string, key: string, value: Value | null) => call<null>('set_property', { path, key, value })
export const references = (path: string) => call<{ linked: Reference[]; mentions: Reference[] }>('references', { path })
export const createText = (path: string, content: string) => call<null>('create_text', { path, content })
/** '' turns quick capture off; rejects with why it can't be on. */
export const setCaptureShortcut = (shortcut: string) => call<null>('set_capture_shortcut', { shortcut })
export const captureAppend = (text: string) => call<null>('capture_append', { text })
export const captureClose = () => call<null>('capture_close')
export const setBlockExternal = (on: boolean) => call<null>('set_block_external', { on })
export const importPaths = (paths: string[]) => call<string[]>('import_paths', { paths })
export const versionContent = (path: string, id: string) => call<string>('version_content', { path, id })
export const agentChanges = () => call<AgentChange[]>('agent_changes')
export const keepChange = (path: string) => call<null>('keep_change', { path })
export const undoChange = (path: string) => call<boolean>('undo_change', { path })
export const trash = (path: string) => call<boolean>('trash', { path })
export const importFiles = () => call<string[]>('import_files')
export const neighbors = (path: string, depth: number) => call<Hood>('neighbors', { path, depth })
export const graph = () => call<GraphData>('graph')
export const history = (path: string) => call<string[]>('history', { path })
export const restore = (path: string, id: string) => call<null>('restore', { path, id })
export const openExternal = (url: string) => call<null>('open_external', { url })
export const agentCommand = () => call<string>('agent_command')
export const exportZip = () => call<string>('export_zip')
export const importZip = () => call<ImportResult | null>('import_zip')
export type Brought = { folder: string; pages: number; databases: number; files: number; skipped: { name: string; reason: string }[] }
/** Shows the native picker; null if cancelled. Nothing is written until `bringImport`. */
export const bringPreview = (kind: 'notion' | 'folder') => call<Brought | null>('bring_preview', { kind })
export const bringImport = () => call<Brought>('bring_import')
export type Query = { text: string; case: boolean; word: boolean; regex: boolean }
export type Hit = { line: number; pieces: { pre: string; hit: string; new: string }[]; tail: string }
/** Files that weren't looked in: how many, and the first of them. */
export type Unread = { reason: string; count: number; paths: string[] }
export type Found = { files: { path: string; revision: string; big: boolean; hits: Hit[] }[]; capped: boolean; unread: Unread[] }
export type Listed<T> = { items: T[]; capped: boolean; unread: Unread[] }
export type Changed = { path: string; id: string; revision: string }
export type Outcome = { count: number; changed: Changed[]; skipped: { path: string; reason: string }[] }
export type Task = { path: string; line: number; raw: string; text: string; done: boolean; due: string }
export const find = (query: Query, withText: string) => call<Found>('find', { query, with: withText })
export const replace = (query: Query, withText: string, picks: { path: string; revision: string; lines: number[] }[]) =>
  call<Outcome>('replace', { query, with: withText, picks })
export const undoRewrite = (files: Changed[]) => call<Outcome>('undo_rewrite', { files })
export const tags = () => call<Listed<{ tag: string; paths: string[] }>>('tags')
export const retag = (from: string, to: string | null) => call<Outcome>('retag', { from, to })
export const tasks = () => call<Listed<Task>>('tasks')
export const setTask = (t: Task, done: boolean) => call<null>('set_task', { path: t.path, line: t.line, expected: t.raw, done })
export const memoryMode = () => call<'local' | 'server' | ''>('memory_mode')
export const memoryContext = () => call<string>('memory_context')
export const recall = (q: string) => call<string>('recall', { q })
export const setFullscreen = (on: boolean) => call<null>('set_fullscreen', { on })
/** The second window of a talk. False means none opened (one screen and not `anyway`). */
export const presenter = (open: boolean, anyway = false) => call<boolean>('presenter', { open, anyway })
/** "" if cancelled. */
export const exportHtml = (name: string, html: string) => call<string>('export_html', { name, html })

export type TerminalSetup = { shells: { name: string }[]; windows: number }
export type TerminalOut = (o: ArrayBuffer | { exit: number }) => void
/** Ends any terminal left from before; call once, before the first opens. */
export const terminalSetup = () => call<TerminalSetup>('terminal_setup')
export function terminalOpen(shell: string, cols: number, rows: number, cb: TerminalOut) {
  const out = mock ? cb : new Channel<ArrayBuffer | { exit: number }>(cb)
  return call<number>('terminal_open', { shell, cols, rows, out })
}
/** Runs one program, not a shell, in a terminal that ends with it. Rejects in a folder that isn't trusted. */
export function terminalRun(words: string[], env: Record<string, string>, cols: number, rows: number, cb: TerminalOut) {
  const out = mock ? cb : new Channel<ArrayBuffer | { exit: number }>(cb)
  return call<number>('terminal_run', { words, env, cols, rows, out })
}
/** Which of these programs are installed. */
export const programs = (names: string[]) => call<string[]>('programs', { names })
export const trusted = () => call<boolean>('trusted')
export const trustFolder = (root: string) => call<null>('trust_folder', { root })
export const terminalWrite = (id: number, data: string) => call<null>('terminal_write', { id, data })
/** Tells the shell side how much is on screen; it holds a program that is too far ahead. */
export const terminalDrawn = (id: number, n: number) => call<null>('terminal_drawn', { id, n })
export const terminalResize = (id: number, cols: number, rows: number) => call<null>('terminal_resize', { id, cols, rows })
export const terminalClose = (id: number) => call<null>('terminal_close', { id })
/** What runs in the terminals, besides the shells themselves. */
export const terminalBusy = () => call<{ id: number; name: string }[]>('terminal_busy')

/** URL of a vault file, served by the `vault` scheme. Slashes stay, so relative links inside HTML pages work. */
export const vaultURL = (path: string): string =>
  mock ? mock.vaultURL(path) : convertFileSrc('', 'vault') + path.split('/').map(encodeURIComponent).join('/')

/** `cb` gets the changed paths; [] means everything may have changed. */
export function onVaultChanged(cb: (paths: string[]) => void): () => void {
  if (mock) return mock.onVaultChanged(cb)
  const off = listen<string[]>('vault-changed', (e) => cb(e.payload ?? []))
  return () => void off.then((f) => f())
}

/** `canClose` runs before the window closes; resolving false keeps it open. */
export function onClose(canClose: () => Promise<boolean>, dirty: () => boolean): () => void {
  if (mock) {
    (window as any).__canClose = canClose
    const h = (e: BeforeUnloadEvent) => { if (dirty()) { canClose(); e.preventDefault() } }
    window.addEventListener('beforeunload', h)
    return () => window.removeEventListener('beforeunload', h)
  }
  const off = getCurrentWindow().onCloseRequested(async (e) => { if (!(await canClose())) e.preventDefault() })
  return () => void off.then((f) => f())
}
