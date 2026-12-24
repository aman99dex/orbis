// Code help: completion, errors, hover and definitions from a language server that is already on
// this computer (src-tauri/src/lsp.rs starts it). Such a server runs code from the folder (build
// scripts, plugins), so it starts only from a press of the control in the editor. That holds for one
// language until the app or the folder is closed, or none of its files was open for a while; it is
// not remembered, so that opening a file
// never starts anything, not even in a folder where the person said yes before.
import { LSPClient, LSPPlugin, Workspace, hoverTooltips, serverCompletion, serverDiagnostics, type WorkspaceFile } from '@codemirror/lsp-client'
import { setDiagnostics } from '@codemirror/lint'
import { Compartment, Prec, StateEffect } from '@codemirror/state'
import { EditorView, keymap } from '@codemirror/view'
import { Channel, isTauri } from '@tauri-apps/api/core'
import DOMPurify from 'dompurify'
import * as api from './api'
import { trust } from './jobs'
import { isMod } from './platform'
import { fit, readable, visible } from './said'
import { locate, toUri } from './uri'

/** Bigger files are left alone: every server would have to be sent the whole text. */
const MAX = 1 << 20
const TOO_BIG = 'This file is too big for code help.'
/** A server can take gigabytes, so it ends this long after the last file of its language was closed. */
const IDLE = 5 * 60_000

/** What a language's server may be called, for the trust question. lsp.rs decides what is started. */
const SERVERS: Record<string, string[]> = {
  rust: ['rust-analyzer'], typescript: ['typescript-language-server'], python: ['pyright-langserver', 'basedpyright-langserver', 'pylsp'], go: ['gopls'], c: ['clangd'],
}

// File ending: the language as lsp.rs calls it, and as servers call the file.
const KINDS = new Map([
  ['rs', ['rust', 'rust']], ['go', ['go', 'go']], ['py', ['python', 'python']], ['pyi', ['python', 'python']],
  ...['ts', 'mts', 'cts'].map((e) => [e, ['typescript', 'typescript']] as const), ['tsx', ['typescript', 'typescriptreact']],
  ...['js', 'mjs', 'cjs'].map((e) => [e, ['typescript', 'javascript']] as const), ['jsx', ['typescript', 'javascriptreact']],
  ['c', ['c', 'c']], ...['h', 'cpp', 'cc', 'cxx', 'hpp', 'hh', 'hxx'].map((e) => [e, ['c', 'cpp']] as const),
] as [string, [string, string]][])

export type State = 'off' | 'starting' | 'on'
type Host = {
  onstate: (state: State, server: string) => void
  onerror: (e: string) => void
  /** Opens another file of the folder; lines and columns count from 0. False if the folder doesn't list it. */
  open: (path: string, line: number, column: number) => boolean
}

type Session = { root: string; name: string; on: boolean; client: LSPClient; stop: () => void }
const sessions = new Map<string, Session>()
const watching = new Set<() => void>()
const tell = () => watching.forEach((f) => f())

type Open = WorkspaceFile & { view: EditorView }
/** The files in open editors. The library's own can't hold a file while its next editor takes over. */
class Files extends Workspace {
  files: Open[] = []
  private version = 0
  constructor(client: LSPClient, private root: string, private onfiles: (n: number) => void) { super(client) }

  // Servers write the same file in their own way: file:///C:/a b, file:///c%3A/a%20b.
  getFile(uri: string) {
    const at = locate(this.root, uri), ours = at?.inside ? toUri(this.root, at.path) : uri
    return this.files.find((f) => f.uri === ours) ?? null
  }
  syncFiles() {
    return this.files.flatMap((file) => {
      const plugin = LSPPlugin.get(file.view), changes = plugin?.unsyncedChanges
      if (!plugin || !changes || changes.empty) return []
      const prevDoc = file.doc
      file.doc = file.view.state.doc
      file.version = ++this.version
      plugin.clear()
      return [{ file, prevDoc, changes }]
    })
  }
  openFile(uri: string, languageId: string, view: EditorView) {
    const before = this.files.find((f) => f.uri === uri)
    if (before) this.closeFile(uri, before.view)
    const file = { uri, languageId, version: ++this.version, doc: view.state.doc, view, getView: () => view }
    this.files.push(file)
    this.client.didOpen(file)
    this.onfiles(this.files.length)
  }
  closeFile(uri: string, view: EditorView) {
    const file = this.files.find((f) => f.uri === uri && f.view === view)
    if (!file) return
    this.files = this.files.filter((f) => f !== file)
    this.client.didClose(uri)
    this.onfiles(this.files.length)
  }
}

/** Its answers to "I stopped, as something changed" and "I had too much to do". */
const gaveUp = (e: any) => e?.code === -32801 || e?.code === -32802
/** A server gives up on a question when any file changes meanwhile, by our own autosave too: ask again,
 *  as long as the file asked about is still the one it was sent. */
class Client extends LSPClient {
  async request<Params, Result>(method: string, params: Params): Promise<Result> {
    const uri = (params as any)?.textDocument?.uri, version = () => uri && this.workspace.getFile(uri)?.version, asked = version()
    for (let tries = 1; ; tries++) {
      try { return await super.request<Params, Result>(method, params) } catch (e) {
        if (!gaveUp(e) || tries === 5) throw e
        await new Promise((r) => setTimeout(r, 200 * tries))
        if (version() !== asked) throw e
      }
    }
  }
}

/** What a server says about code can quote anything found in the folder. Text and web links stay,
 *  and of the classes only the editor's own colours. */
function clean(html: string): string {
  const body = DOMPurify.sanitize(html, {
    ALLOWED_TAGS: ['p', 'br', 'hr', 'pre', 'code', 'span', 'em', 'strong', 'del', 'blockquote', 'ul', 'ol', 'li', 'a', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'table', 'thead', 'tbody', 'tr', 'th', 'td'],
    ALLOWED_ATTR: ['href', 'class'], ALLOWED_URI_REGEXP: /^https?:\/\//i, ALLOW_DATA_ATTR: false, ALLOW_ARIA_ATTR: false, RETURN_DOM: true,
  })!
  for (const e of body.querySelectorAll('[class]')) e.className = [...e.classList].filter((c) => c.startsWith('ͼ')).join(' ')
  return body.innerHTML
}

// The library reads Markdown before `clean` sees it, so what would hold that up is taken out here.
const toHTML = LSPPlugin.prototype.docToHTML
LSPPlugin.prototype.docToHTML = function (doc, kind = 'plaintext') {
  if (typeof doc !== 'string') kind = doc.kind
  const { text, markdown } = readable(String(typeof doc === 'string' ? doc : doc.value))
  try { return toHTML.call(this, text, markdown ? kind : 'plaintext') } catch { return toHTML.call(this, text, 'plaintext') }
}

async function start(lang: string, onerror: (e: string) => void) {
  const found = await api.programs(SERVERS[lang])
  // With none installed there is nothing to say yes to; `lsp_start` then says which is needed.
  if ((found.length && !(await trust(found.slice(0, 1)))) || sessions.has(lang)) return
  const [root, cards] = await Promise.all([api.root(), api.cards()])
  if (sessions.has(lang)) return
  let id = 0, over = false, waiting: string[] = [], sending = false
  let hear = (_: string) => {}
  let died = () => {}
  let deaf = () => {}, idle: ReturnType<typeof setTimeout>
  const dead = new Promise<void>((r) => (died = r))
  const text = new TextDecoder()

  const end = () => { over = true; clearTimeout(idle); deaf(); sessions.delete(lang); died(); tell() }
  const stop = () => {
    if (over) return
    end()
    if (id) api.call('lsp_stop', { id }).catch(() => {})
  }
  // rustup leaves a rust-analyzer on every computer that only says it isn't there.
  const stopped = (why: string) => lang === 'rust' && !s.on && /rustup|unknown binary/i.test(why)
    ? 'rust-analyzer isn’t installed yet. Run rustup component add rust-analyzer in a terminal, then try again.'
    : `${s.name} stopped, so code help is off. Check that it is fully installed, then press Turn on code help.${why && ` It said: ${why}`}`
  const heard = (o: ArrayBuffer | { exit: string }) => {
    if (over) return
    if ('exit' in o) { end(); return onerror(stopped(o.exit)) }
    try {
      const message = text.decode(o)
      if (!s.on) {
        // The library would wait for ever after an answer to `initialize` (its first request) with nothing in it.
        const m = JSON.parse(message)
        if (m.id === 1 && !m.method && !m.error && !m.result?.capabilities) { stop(); return onerror(`${s.name} didn’t start: it gave an empty answer.`) }
      }
      hear(message)
    } catch (e) { console.warn(s.name, e) } // one odd message must not end the rest
  }
  // Calls to the Rust side may overtake each other, and messages must not.
  async function send(message: string) {
    waiting.push(message)
    if (sending) return
    sending = true
    while (waiting.length && !over) {
      const messages = waiting
      waiting = []
      await api.call('lsp_send', { id, messages }).catch((e) => console.warn(s.name, e))
    }
    sending = false
  }

  const watchIdle = (files: number) => { clearTimeout(idle); if (!files && !over) idle = setTimeout(stop, IDLE) }
  // Some servers know of files that others make, change or delete only from being told.
  let known = new Set(cards?.map((c) => c.path))
  async function changed(paths: string[]) {
    const now = new Set((await api.cards())?.map((c) => c.path)), before = known
    known = now
    // ponytail: when "everything may have changed", only new and deleted files are told of
    if (!paths.length) paths = [...before, ...now].filter((p) => before.has(p) !== now.has(p))
    const changes = paths.map((p) => ({ uri: toUri(root, p), type: !now.has(p) ? 3 : before.has(p) ? 2 : 1 }))
      .filter((c) => c.type !== 2 || !client.workspace.getFile(c.uri)) // it has the text of open ones already
    if (changes.length && !over) client.notification('workspace/didChangeWatchedFiles', { changes })
  }

  const client = new Client({
    rootUri: toUri(root), timeout: 30_000, sanitizeHTML: clean, workspace: (c) => new Files(c, root, watchIdle),
    notificationHandlers: {
      'window/logMessage': () => true,
      'window/showMessage': (_, p) => { if (p.type === 1) onerror(`${s.name}: ${String(p.message).slice(0, 300)}`); return true },
      // Only made fit here; the library's own then shows them.
      'textDocument/publishDiagnostics': (c, p) => {
        const v = c.workspace.getFile(p.uri)?.getView(), doc = v && LSPPlugin.get(v)?.syncedDoc
        if (doc) p.diagnostics = p.diagnostics.map((d: any) => ({ ...d, message: String(d.message), range: fit(doc, d.range) }))
        return false
      },
    },
    // In place of the language's own completion, which would list the same names twice.
    extensions: [serverCompletion({ override: true }), hoverTooltips(), serverDiagnostics(), [looks]],
  })
  onerror('') // what the last try said
  const s: Session = { root, name: 'The language server', on: false, client, stop }
  sessions.set(lang, s)
  tell()
  try {
    const got = await api.call<{ id: number; name: string }>('lsp_start', { lang, out: isTauri() ? new Channel(heard) : heard })
    id = got.id
    s.name = got.name
    if (over) return void api.call('lsp_stop', { id }).catch(() => {}) // turned off meanwhile
    client.connect({ send, subscribe: (f) => (hear = f), unsubscribe: () => (hear = () => {}) })
    await Promise.race([client.initializing, dead])
    if (over) return
    s.on = true
    deaf = api.onVaultChanged((paths) => changed(paths).catch((e) => console.warn(s.name, e)))
    watchIdle(0) // until a file is opened, which `tell` does now if one is there
    tell()
  } catch (e: any) {
    if (over) return
    stop()
    onerror(id ? `${s.name} didn’t start: ${e?.message ?? e}` : String(e))
  }
}

/** Code help for one editor, or null if there is none for this kind of file. */
export function codeHelp(view: EditorView, path: string, host: Host) {
  const kind = KINDS.get(path.match(/\.(\w+)$/)?.[1].toLowerCase() ?? '')
  if (!kind) return null
  const [lang, languageId] = kind, slot = new Compartment()
  const { onerror } = host
  host = { ...host, onerror: (e) => onerror(visible(e)) }
  let using: Session | undefined, untold = false // saved since the server was last told

  async function jump(pos: number) {
    const plugin = LSPPlugin.get(view), s = using
    if (!plugin || !s?.client.serverCapabilities?.definitionProvider) return
    s.client.sync()
    const asked = view.state.doc
    try {
      const found = await s.client.request<unknown, any>('textDocument/definition', { textDocument: { uri: plugin.uri }, position: plugin.toPosition(pos) })
      const to = Array.isArray(found) ? found[0] : found
      if (!to || using !== s || view.state.doc !== asked) return // nothing there, this editor is gone, or the places have moved
      const at = locate(s.root, to.uri), { line, character } = to.range?.start ?? { line: 0, character: 0 }
      if (!at) return
      if (!at.inside) host.onerror(`That is defined outside this folder, in ${at.path}. Orbis only opens files in this folder.`)
      else if (s.client.workspace.getFile(to.uri)?.getView() !== view) {
        if (!host.open(at.path, line, character)) host.onerror(`That is defined in ${at.path}, which Orbis doesn’t show.`)
      } else {
        const anchor = plugin.fromPosition(fit(asked, { start: { line, character } }).start)
        view.dispatch({ selection: { anchor }, effects: EditorView.scrollIntoView(anchor, { y: 'center' }), userEvent: 'select.definition' })
      }
    } catch (e: any) { if (using === s && view.state.doc === asked && e?.code !== -32800) host.onerror(`${s.name}: ${gaveUp(e) ? 'busy with a change. Try again in a moment.' : e?.message ?? e}`) }
  }
  const jumping = Prec.highest([
    keymap.of([{ key: 'F12', run: (v) => { jump(v.state.selection.main.head); return true } }]),
    EditorView.domEventHandlers({
      mousedown: (e) => e.button === 0 && isMod(e), // no second cursor there
      click: (e, v) => {
        const pos = isMod(e) ? v.posAtCoords({ x: e.clientX, y: e.clientY }) : null
        if (pos === null) return false
        v.dispatch({ selection: { anchor: pos } })
        jump(pos)
        return true
      },
    }),
  ])

  function refresh() {
    if (!watching.has(refresh)) return // closed
    const s = sessions.get(lang), next = s?.on && view.state.doc.length <= MAX ? s : undefined
    host.onstate(next ? 'on' : s && !s.on ? 'starting' : 'off', s?.name ?? '')
    if (next === using) return
    if (using && s?.on) host.onerror(TOO_BIG)
    using = next
    view.dispatch({ effects: slot.reconfigure(next ? [next.client.plugin(toUri(next.root, path), languageId), jumping] : []) })
    if (!next) view.dispatch(setDiagnostics(view.state, []))
  }
  // Links in what a server says open in the browser, never in this window.
  const link = (e: MouseEvent) => {
    const a = (e.target as Element).closest?.('.cm-lsp-documentation a')
    if (!a) return
    e.preventDefault()
    const href = a.getAttribute('href')
    view.focus()
    if (href && e.type === 'click') api.openExternal(href).catch((e) => host.onerror(String(e)))
  }
  view.dom.addEventListener('click', link)
  view.dom.addEventListener('auxclick', link)
  view.dispatch({ effects: StateEffect.appendConfig.of([slot.of([]), EditorView.updateListener.of((u) => {
    if ((u.startState.doc.length > MAX) !== (u.state.doc.length > MAX)) queueMicrotask(refresh)
  })]) })
  watching.add(refresh)
  refresh()

  return {
    /** Only ever from the person's press: this is what starts a server. */
    toggle() {
      const s = sessions.get(lang)
      if (view.state.doc.length > MAX) host.onerror(TOO_BIG)
      else if (s) s.stop()
      else start(lang, host.onerror).catch((e) => host.onerror(String(e)))
    },
    saved() { untold = true },
    check,
    close() { if (untold) check(); watching.delete(refresh); using = undefined },
  }
  /** Many servers build the whole project when told of a save, so only Ctrl+S and leaving the file do that, not every autosave. */
  function check() {
    untold = false
    const sync = using?.client.serverCapabilities?.textDocumentSync, save = typeof sync === 'object' && sync.save
    if (!using || !save) return
    using.client.sync()
    using.client.notification('textDocument/didSave', { textDocument: { uri: toUri(using.root, path) }, ...(typeof save === 'object' && save.includeText ? { text: view.state.doc.toString() } : {}) })
  }
}

const looks = EditorView.theme({
  '.cm-tooltip.cm-tooltip-hover': { maxWidth: 'min(620px, calc(100vw - 40px))', fontFamily: 'var(--ui)', fontSize: '15px' },
  '.cm-lsp-documentation': { maxHeight: '300px', overflow: 'auto', padding: '6px 12px', lineHeight: '1.45', overflowWrap: 'anywhere' },
  '.cm-lsp-documentation pre, .cm-lsp-documentation code': { fontFamily: 'var(--mono)', fontSize: '13px', whiteSpace: 'pre-wrap' },
  '.cm-lsp-documentation hr': { border: 'none', borderTop: '1px solid var(--line)' },
  '.cm-lsp-documentation a': { color: 'var(--agent)' },
  '.cm-lsp-documentation :is(h1, h2, h3, h4, h5, h6)': { fontSize: '1em', margin: '8px 0 2px' },
  '.cm-tooltip .cm-diagnostic': { padding: '6px 12px', whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' },
  '.cm-tooltip .cm-diagnostic-error': { borderLeftColor: 'var(--danger)' },
  '.cm-tooltip.cm-completionInfo': { maxWidth: '360px', padding: '2px 0', fontFamily: 'var(--ui)', fontSize: '14.5px' },
})
