// One terminal: xterm.js on the page, a shell on the Rust side. Loaded when the first one opens.
import '@xterm/xterm/css/xterm.css'
import { Terminal, type ILink, type ITheme } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import { SearchAddon } from '@xterm/addon-search'
import { WebLinksAddon } from '@xterm/addon-web-links'
import * as api from './api'
import { isMod, os } from './platform'
import type { Job } from './jobs'
import { isDark, onTheme } from './scene'
import { listener } from './project'

/** Bytes drawn before the shell side is told, so a flood isn't answered piece by piece. */
const REPORT = 64 << 10
const MARKS = { matchBackground: '#7A66B8', activeMatchBackground: '#CF7A1C', matchOverviewRuler: '#7A66B8', activeMatchColorOverviewRuler: '#CF7A1C' }

function theme(): ITheme {
  const css = getComputedStyle(document.documentElement), v = (n: string) => css.getPropertyValue(n).trim()
  const [red, green, yellow, blue, magenta, cyan] = ['--danger', '--code-text', '--code-value', '--code-call', '--code-word', '--code-type'].map(v)
  const [ink, dim, back] = [v('--ink'), v('--ink-3'), v('--term')], dark = isDark()
  return {
    background: back, foreground: ink, cursor: v('--agent'), cursorAccent: back, selectionBackground: v('--mark'),
    red, green, yellow, blue, magenta, cyan, brightRed: red, brightGreen: green, brightYellow: yellow, brightBlue: blue, brightMagenta: magenta, brightCyan: cyan,
    black: dark ? '#0B0818' : '#17122B', brightBlack: dim, white: dark ? '#C3B8DF' : '#4B4465', brightWhite: ink,
    scrollbarSliderBackground: v('--soft') + '66', scrollbarSliderHoverBackground: v('--soft') + 'AA', scrollbarSliderActiveBackground: v('--soft'),
  }
}

export type Opts = {
  shell: string
  /** One program instead of the shell; see jobs.ts. */
  job?: Job
  windows: number
  scale: number
  /** The app's file for a path printed in the terminal, if there is one. */
  find: (path: string) => string | undefined
  onfile: (path: string, line: number) => void
  ontitle: (title: string) => void
  onexit: (code: number) => void
  onsearch: () => void
  onerror: (e: unknown) => void
}

// path/to/file.ext, then :12 or (12) or Python's `", line 12`
const PATH = /((?:[A-Za-z]:)?[\w@.\-+~/\\]*[\w\-+]\.\w{1,12}|(?:[\w@.\-+]+[/\\])+[\w.\-+]+)(?:(?::|\()(\d+)|", line (\d+))?/g

export async function start(host: HTMLElement, opts: Opts) {
  const size = (scale: number) => Math.round(14 * scale)
  await document.fonts.load('14px "JetBrains Mono Variable"').catch(() => {}) // measured once, so it has to be there
  const term = new Terminal({
    fontFamily: getComputedStyle(document.documentElement).getPropertyValue('--mono') + ', "CaskaydiaCove Nerd Font", "CaskaydiaMono Nerd Font", "MesloLGM Nerd Font", "JetBrainsMono Nerd Font", "FiraCode Nerd Font", "Hack Nerd Font", "Symbols Nerd Font Mono"',
    fontSize: size(opts.scale), lineHeight: 1.2, cursorBlink: true, scrollback: 10_000, minimumContrastRatio: 4.5, theme: theme(),
    allowProposedApi: true, // the search marks need it
    macOptionIsMeta: false, rightClickSelectsWord: false,
    windowsPty: opts.windows ? { backend: 'conpty', buildNumber: opts.windows } : undefined,
    linkHandler: { activate: (e, url) => web(e, url) },
  })
  // As in an editor: a plain click is for selecting, so a link needs the key held.
  const web = (e: MouseEvent, url: string) => { if (isMod(e)) api.openExternal(url).catch(opts.onerror) }
  const fit = new FitAddon(), search = new SearchAddon()
  term.loadAddon(fit); term.loadAddon(search); term.loadAddon(new WebLinksAddon(web))
  term.open(host)
  fit.fit()

  term.registerLinkProvider({
    provideLinks(y, done) {
      const buf = term.buffer.active
      let from = y - 1, to = y
      while (from > 0 && y - from < 20 && buf.getLine(from)?.isWrapped) from--
      while (to - from < 20 && buf.getLine(to)?.isWrapped) to++
      let text = ''
      for (let i = from; i < to; i++) text += buf.getLine(i)?.translateToString(false, 0, term.cols).padEnd(term.cols) ?? ''
      const place = (i: number) => ({ x: (i % term.cols) + 1, y: from + Math.floor(i / term.cols) + 1 })
      const links: ILink[] = []
      for (const m of text.matchAll(PATH)) {
        const file = opts.find(m[1])
        if (file) links.push({ text: m[0], range: { start: place(m.index), end: place(m.index + m[0].length - 1) }, activate: (e) => { if (isMod(e)) opts.onfile(file, Math.max(0, Number(m[2] ?? m[3] ?? 1) - 1)) } })
      }
      done(links)
    },
  })

  let id = 0, over = false, disposed = false
  // One write at a time: calls to the Rust side may overtake each other, and typing must not.
  let typed = '', writing = false
  async function send(data: string) {
    typed += data
    if (writing || !id) return
    writing = true
    while (typed && !over) {
      const now = typed
      typed = ''
      await api.terminalWrite(id, now).catch(() => {})
    }
    writing = false
  }
  term.onData((d) => { if (!over) send(d) })
  term.onBinary((d) => { if (!over) send(d) })
  term.onTitleChange(opts.ontitle)

  const copy = () => navigator.clipboard.writeText(term.getSelection()).then(() => term.clearSelection(), opts.onerror)
  term.attachCustomKeyEventHandler((e) => {
    if (e.type !== 'keydown') return true
    // On a Russian or Greek layout the C key types another letter; its key code is still C.
    const k = e.key.length === 1 ? String.fromCharCode(e.keyCode).toLowerCase() : e.key.toLowerCase(), ctrl = e.ctrlKey && !e.altKey && !e.metaKey
    if (over && k === 'tab') return false // nothing is left to type into, so Tab moves on
    if (os !== 'mac' && ctrl && k === 'c' && (e.shiftKey || (os === 'windows' && term.hasSelection()))) {
      e.preventDefault() // Ctrl+Shift+C would open the web inspector
      if (term.hasSelection()) copy()
      return false
    }
    // Left to the browser, which pastes; the terminal then brackets it for programs that ask.
    if (os !== 'mac' && ctrl && k === 'v' && (e.shiftKey || os === 'windows')) return false
    if (isMod(e) && k === 'f' && (os === 'mac' || e.shiftKey)) { e.preventDefault(); e.stopPropagation(); opts.onsearch(); return false }
    return !(e.ctrlKey && k === 'tab') && !(over && isMod(e)) // nothing runs here, so Ctrl+K and the like go to the app
  })

  let seen = 0
  const hear = listener() // for local addresses, which Project scripts offers to show
  // A quick program can end before the page has its id; the end waits until this terminal is handed over.
  let ready = () => {}
  const handed = new Promise<void>((r) => (ready = r))
  const got = (o: ArrayBuffer | { exit: number }) => {
    if (disposed) return
    if (!(o instanceof ArrayBuffer)) {
      over = true
      term.write('', () => handed.then(() => { if (!disposed) opts.onexit(o.exit) })) // after everything before it is drawn
      return
    }
    const bytes = new Uint8Array(o)
    hear(bytes)
    term.write(bytes, () => {
      seen += bytes.length
      if (seen >= REPORT && id) { api.terminalDrawn(id, seen).catch(() => {}); seen = 0 }
    })
  }
  try {
    id = await (opts.job ? api.terminalRun(opts.job.words, opts.job.env ?? {}, term.cols, term.rows, got) : api.terminalOpen(opts.shell, term.cols, term.rows, got))
  } catch (e) { term.dispose(); throw e }
  send('')
  if (seen) { api.terminalDrawn(id, seen).catch(() => {}); seen = 0 }

  let sizing = 0
  term.onResize(({ cols, rows }) => {
    clearTimeout(sizing) // dragging the edge gives many sizes; programs repaint for each
    sizing = window.setTimeout(() => api.terminalResize(id, cols, rows).catch(() => {}), 60)
  })
  const refit = () => { if (host.clientWidth > 40 && host.clientHeight > 20) fit.fit() }
  const watch = new ResizeObserver(refit)
  watch.observe(host)
  // The first size may have changed while the shell started.
  api.terminalResize(id, term.cols, term.rows).catch(() => {})
  const offTheme = onTheme(() => (term.options.theme = theme()))
  setTimeout(ready) // once the caller has what is returned here

  return {
    id,
    focus: () => term.focus(),
    stopJob: () => send('\x03'),
    note: (s: string) => term.write(`\r\n\x1b[90m${s}\x1b[0m\r\n`),
    scale(n: number) { if (term.options.fontSize !== size(n)) { term.options.fontSize = size(n); refit() } },
    find: (s: string, back = false) => (s ? search[back ? 'findPrevious' : 'findNext'](s, { decorations: MARKS }) : (search.clearDecorations(), false)),
    unfind: () => { search.clearDecorations(); term.clearSelection() },
    /** All that was printed and is still kept, long lines whole. */
    text() {
      const b = term.buffer.normal
      let out = ''
      for (let i = 0; i < b.length; i++) {
        const goesOn = b.getLine(i + 1)?.isWrapped
        // A wide character that didn't fit leaves the last cell of its line empty.
        const short = goesOn && !b.getLine(i)!.getCell(term.cols - 1)?.getCode() && b.getLine(i + 1)!.getCell(0)?.getWidth() === 2
        out += (b.getLine(i)?.translateToString(!goesOn, 0, short ? term.cols - 1 : undefined) ?? '') + (goesOn ? '' : '\n')
      }
      return out.trimEnd()
    },
    stop() {
      disposed = true
      offTheme(); watch.disconnect(); clearTimeout(sizing)
      term.dispose()
      if (!over) api.terminalClose(id).catch(() => {})
    },
  }
}
export type Term = Awaited<ReturnType<typeof start>>
