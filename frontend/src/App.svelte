<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { isTauri } from '@tauri-apps/api/core'
  import { getCurrentWebview } from '@tauri-apps/api/webview'
  import * as api from './lib/api'
  import Titlebar from './lib/Titlebar.svelte'
  import Sidebar from './lib/Sidebar.svelte'
  import Home from './lib/Home.svelte'
  import Palette, { type Command } from './lib/Palette.svelte'
  import Icon from './lib/Icon.svelte'
  import Viewer from './lib/Viewer.svelte'
  import Editor from './lib/Editor.svelte'
  import Draw from './lib/Draw.svelte'
  import CardPanel from './lib/CardPanel.svelte'
  import Graph from './lib/Graph.svelte'
  import Slides from './lib/Slides.svelte'
  import Memory from './lib/Memory.svelte'
  import BringIn from './lib/BringIn.svelte'
  import Terminals from './lib/Terminals.svelte'
  import Shortcuts from './lib/Shortcuts.svelte'
  import Find from './lib/Find.svelte'
  import Tags from './lib/Tags.svelte'
  import Tasks from './lib/Tasks.svelte'
  import Trust from './lib/Trust.svelte'
  import Git from './lib/Git.svelte'
  import RunButton from './lib/RunButton.svelte'
  import { serve, type Job } from './lib/jobs'
  import { runActions } from './lib/run.svelte'
  import { agentActions } from './lib/agents.svelte'
  import { isMod, modKey } from './lib/platform'
  import { agentName, ago, findFile, frontmatterLength } from './lib/changes'
  import skill from '../../docs/agent-skill/SKILL.md?raw'
  import ViewPane from './lib/ViewPane.svelte'
  import { isView, makeView, type View } from './lib/view'
  import { isCode } from './lib/code'
  import { daily, fromTemplate, templates } from './lib/notes'
  import { moved, within } from './lib/tree'
  import { os } from './lib/platform'

  type Mode = 'view' | 'edit' | 'orbit' | 'memory' | 'find' | 'tags' | 'tasks' | 'git'
  const PANES = { git: 'Git', find: 'Find in all notes', tags: 'Tags', tasks: 'Tasks', orbit: 'Connections', memory: 'Memory' }
  let cards = $state<api.Card[]>([])
  let folders = $state<string[]>([])
  let changes = $state<api.AgentChange[]>([])
  let info = $state<api.FolderInfo | null>(null)
  let tabs = $state<string[]>([])
  let current = $state<string | null>(null) // the open document; null is Home
  let doc = $state<api.Doc | null>(null)
  // Editor, or Draw for a drawing, which takes no pasted images
  let editor = $state<Pick<Editor, 'flush' | 'sync' | 'unsaved' | 'conflicted'> & Partial<Pick<Editor, 'addImages' | 'goto'>>>()
  let sidebar = $state<Sidebar>()
  let mode = $state<Mode>('view')
  let presenting = $state(false)
  let palette = $state(false)
  let panel = $state(read('orbis-panel') !== 'off')
  // Narrow windows have no room for the panel beside the note: it opens over it, on request.
  const small = matchMedia('(max-width: 900px)')
  let narrow = $state(small.matches)
  let over = $state(false)
  // Drawings and code want the width, so the panel starts closed there and is remembered apart.
  let widePanel = $state(read('orbis-panel-wide') === 'on')
  $effect(() => store('orbis-panel-wide', widePanel ? 'on' : 'off'))
  let cardPanel = $state<CardPanel | null>()
  const drawing = $derived(!!doc?.text && /\.excalidraw$/i.test(doc.card.path))
  const code = $derived(!!doc?.text && isCode(doc.card.path))
  const panelShown = $derived(narrow ? over : drawing || code ? widePanel : panel)
  async function togglePanel() {
    if (panelShown && !((await cardPanel?.flush()) ?? true)) return
    if (narrow) over = !over
    else if (drawing || code) widePanel = !widePanel
    else panel = !panel
  }
  $effect(() => { void current; over = false })
  let split = $state(read('orbis-split') === 'on')
  $effect(() => store('orbis-split', split ? 'on' : 'off'))
  let dropping = $state(false)
  let error = $state('')
  let notice = $state('')
  let agentCmd = $state('')
  let connect = $state<HTMLDialogElement>()
  let memoryMode = $state('')
  let bringIn = $state<BringIn>()
  let terminals = $state<Terminals>()
  let shells = $state.raw<api.TerminalSetup | null>(null) // set once a terminal is asked for
  let terminalShown = $state(false)
  let trust = $state<Trust>()
  let theme = $state(read('orbis-theme'))
  let shortcuts = $state<Shortcuts>()
  let focusMode = $state(false)
  let textScale = $state(Number(read('orbis-text-scale')) || 1)
  const resize = (step: number) => (textScale = step ? Math.min(2, Math.max(0.7, Math.round((textScale + step) * 10) / 10)) : 1)
  let capture = $state(read('orbis-capture') || 'CommandOrControl+Shift+Space')
  let captureNote = $state('')

  function read(key: string): string {
    try { return localStorage.getItem(key) || '' } catch { return '' }
  }
  function store(key: string, value: string) {
    try { localStorage.setItem(key, value) } catch {}
  }
  $effect(() => {
    if (theme) document.documentElement.dataset.theme = theme
    else delete document.documentElement.dataset.theme
    store('orbis-theme', theme)
  })
  $effect(() => store('orbis-panel', panel ? 'on' : 'off'))
  $effect(() => {
    document.documentElement.style.setProperty('--text-scale', String(textScale))
    store('orbis-text-scale', String(textScale))
  })
  $effect(() => {
    store('orbis-capture', capture)
    api.setCaptureShortcut(capture === 'off' ? '' : capture).then(() => (captureNote = ''), (e) => (captureNote = String(e)))
  })

  // Tabs are remembered per folder, once they have been restored.
  let restored = $state(false)
  $effect(() => {
    if (restored && info) store(`orbis-tabs:${info.root}`, JSON.stringify({ tabs, active: current }))
  })

  // Pinned files, remembered per folder. A pin whose file is missing is not shown.
  let pins = $state<string[]>([])
  $effect(() => {
    if (restored && info) store(`orbis-pins:${info.root}`, JSON.stringify(pins))
  })
  const togglePin = (path: string) => (pins = pins.includes(path) ? pins.filter((p) => p !== path) : [...pins, path])

  // The documents visited, and where in that list we are.
  let visited = $state<string[]>([])
  let spot = $state(-1)
  /** The place in `visited` one step back or forward, past deleted files; -1 if there is none. */
  function step(by: 1 | -1) {
    const on = current === visited[spot] && (mode === 'view' || mode === 'edit')
    // Away from the list's own document (Home, a pane), "back" means return to it.
    for (let i = by < 0 && !on ? spot : spot + by; i >= 0 && i < visited.length; i += by)
      if (!(on && visited[i] === current) && cards.some((c) => c.path === visited[i])) return i
    return -1
  }
  const back = $derived(step(-1)), forward = $derived(step(1))
  function go(by: 1 | -1) {
    const i = by < 0 ? back : forward
    if (i >= 0) open(visited[i], { visit: i })
  }

  // Everything that remembers a path follows a rename or move.
  function follow(from: string, to: string) {
    const next = (p: string) => moved(p, from, to)
    tabs = tabs.map(next); pins = pins.map(next); visited = visited.map(next)
    for (const p of [...fresh]) if (next(p) !== p) { fresh.delete(p); fresh.add(next(p)) }
    sidebar?.moved(from, to)
  }
  // Forgets what was deleted.
  function forget(gone: string) {
    const stays = (p: string) => !within(p, gone)
    tabs = tabs.filter(stays); pins = pins.filter(stays)
    spot = visited.slice(0, spot + 1).filter(stays).length - 1
    visited = visited.filter(stays)
  }

  const changed = $derived(new Set(changes.map((c) => c.path)))
  const home = $derived(!current && (mode === 'view' || mode === 'edit'))

  async function refresh() {
    const [c, f, a] = await Promise.all([api.cards(), api.folders(), api.agentChanges()])
    cards = c ?? []; folders = f ?? []; changes = a ?? []
    const have = new Set(cards.map((x) => x.path))
    if (tabs.some((p) => p !== current && !have.has(p))) tabs = tabs.filter((p) => p === current || have.has(p))
  }
  const fail = (e: unknown) => { error = String(e) }

  // Every way out of the editor goes through here, so typed text is on disk first.
  let goneWarned = '', cardWarned = ''
  async function leave() {
    const typed = !editor || (await editor.flush())
    if (typed && ((await cardPanel?.flush()) ?? true)) { cardWarned = ''; return true }
    if (!current) return false
    if (cards.some((c) => c.path === current)) {
      if (!typed) return false
      // A card that can't be saved (a read-only note, broken properties) must not lock you in.
      if (cardWarned === current) { cardWarned = ''; return true }
      cardWarned = current
      error = `${error.replace(/\.$/, '')}. Leaving again discards what you typed in the info panel.`
      return false
    }
    // The file is gone, so there is nowhere to save to: warn once, then let go.
    if (goneWarned === current) return true
    goneWarned = current
    error = `${current} was removed on disk. Copy your unsaved text; leaving again discards it.`
    return false
  }
  let nav = 0

  // A note made here is untitled.md until it is left for the first time; then its file takes the title.
  const fresh = new Set<string>()
  async function nameNew(path: string | null) {
    if (!path || !fresh.has(path)) return
    fresh.delete(path)
    try {
      const { title } = (await api.openDoc(path)).card
      const name = title.replace(/[\\/:*?"<>|#^[\]]/g, ' ').replace(/\s+/g, ' ').trim().replace(/^\.+|\.+$/g, '').slice(0, 80).trim()
      if (!name || /^untitled/i.test(name)) return
      const now = await api.rename(path, path.slice(0, path.lastIndexOf('/') + 1) + name + '.md')
      follow(path, now)
      await refresh()
    } catch {} // a file by that name exists: it stays untitled.md, with its own title
  }

  async function open(path: string, { m = mode === 'edit' && /\.(md|markdown|txt)$/i.test(path) ? 'edit' : 'view', newTab = false, visit }: { m?: Mode; newTab?: boolean; visit?: number } = {}) {
    const n = ++nav
    try {
      if (!(await leave())) return
      const d = await api.openDoc(path)
      if (!(await leave()) || n !== nav) return // typed while it loaded
      const left = current
      if (!tabs.includes(path)) {
        const i = current ? tabs.indexOf(current) : -1
        if (i >= 0 && !newTab) tabs[i] = path // a plain click reuses the active tab
        else tabs.push(path)
      }
      doc = d
      current = path
      if (visit !== undefined) spot = visit
      else if (visited[spot] !== path) { visited = [...visited.slice(0, spot + 1), path]; spot = visited.length - 1 }
      mode = m === 'edit' && (!d.text || isCode(path)) ? 'view' : m // code has one view, and it can be typed in
      error = ''
      if (left !== path) nameNew(left)
    } catch (e) { fail(e) }
  }
  const openFile = (path: string, newTab = false) => open(path, { m: mode === 'edit' && (path === current || /\.(md|markdown|txt)$/i.test(path)) ? mode : 'view', newTab })

  async function goHome() {
    const n = ++nav
    if (!(await leave()) || n !== nav) return false
    const left = current
    current = null; doc = null; mode = 'view'
    nameNew(left)
    return true
  }

  async function closeTab(path: string) {
    if (path !== current) { tabs = tabs.filter((p) => p !== path); return }
    const i = tabs.indexOf(path), next = tabs[i + 1] ?? tabs[i - 1]
    if (next) { await open(next); if (current !== next) return }
    else if (!(await goHome())) return
    tabs = tabs.filter((p) => p !== path)
  }

  function cycle(step: number) {
    const all = [null, ...tabs]
    const next = all[(all.indexOf(current) + step + all.length) % all.length]
    if (next) open(next)
    else goHome()
  }

  async function setMode(m: Mode) {
    if (current) await open(current, { m })
    else mode = m
  }
  const toggleMode = (m: Mode) => setMode(mode === m ? 'view' : m)

  async function openAt(path: string, line: number) {
    await open(path, { m: 'edit' })
    await tick()
    if (current === path) editor?.goto?.(line)
  }

  async function present() {
    if (!current || !canPresent) return
    await open(current, { m: mode })
    if (editor?.unsaved()) return
    ;(document.activeElement as HTMLElement | null)?.blur() // keys must drive the slides, not the editor
    presenting = true
  }

  async function exportAs(kind: 'pdf' | 'slides' | 'html', path = current) {
    if (!path) return
    try {
      await open(path, { m: path === current ? mode : 'view' }) // the file as it is now, typed text included
      if (current !== path || !doc || editor?.unsaved()) return
      const { exportDoc } = await import('./lib/present')
      notice = (await exportDoc(doc, kind)) || notice
    } catch (e) { fail(e) }
  }

  // Re-read the open file after it may have changed; the editor decides what to keep.
  async function reload() {
    const p = current
    if (!p) return
    try {
      const d = editor ? await editor.sync() : await api.openDoc(p)
      if (d && current === p) doc = d
    } catch (e) {
      if (current !== p) return
      if (cards.some((c) => c.path === p)) fail(e)
      else if (editor?.unsaved() || cardPanel?.unsaved()) error = `${p} was removed on disk. Your unsaved text is still here; copy it before leaving.`
      else { current = null; doc = null; tabs = tabs.filter((t) => t !== p) }
    }
  }

  async function create(kind: string, folder: string | null = sidebar?.folderForNew() ?? null) {
    try {
      if (!(await leave())) return
      const p = await api.create(kind, '', folder)
      if (p.endsWith('.md')) fresh.add(p)
      await refresh()
      await open(p, { m: 'edit' })
    } catch (e) { fail(e) }
  }

  async function createFile(path: string) {
    try {
      if (cards.some((c) => c.path.toLowerCase() === path.toLowerCase())) throw `${path} already exists`
      if (!(await leave())) return
      await api.createText(path, '')
      await refresh()
      await open(path, { m: 'edit' })
    } catch (e) { fail(e) }
  }

  async function createFolder(path: string) {
    try { await api.createFolder(path); await refresh() } catch (e) { fail(e) }
  }

  // Renaming changes the file name and, so the list shows what was typed, the title.
  async function rename(path: string, typed: string) {
    const note = /\.(md|markdown)$/i.test(path)
    // In a note's name # ^ [ ] would break links to it.
    const name = typed.replace(note ? /[\\/:*?"<>|#^[\]]/g : /[\\/:*?"<>|]/g, ' ').replace(/\s+/g, ' ').trim().replace(/^\.+/, '')
    const card = cards.find((c) => c.path === path)
    if (!name || !card || name === card.title) return
    const file = path.slice(path.lastIndexOf('/') + 1), dot = file.lastIndexOf('.')
    // Code files show their whole name, so the ending can be typed; without one the old stays.
    const ext = card.title === file && /\.\w+$/.test(name) ? '' : file.match(/\.view\.json$/i)?.[0] ?? (dot > 0 ? file.slice(dot) : '')
    await relocate(path, path.slice(0, path.length - file.length) + name + ext, api.rename, async (now) => {
      if (note) await retitle(now, card.title, name)
      await refresh()
      const after = cards.find((c) => c.path === now)
      if (after && after.title !== name && after.title !== now.slice(now.lastIndexOf('/') + 1) && !isView(now)) { await api.setTitle(now, name); await refresh() }
    })
  }

  // Moves a file or folder. Typed text is saved first, and what was open is opened again.
  async function relocate(from: string, to: string, call: (from: string, to: string) => Promise<string>, then: (now: string) => Promise<unknown> = () => refresh()) {
    const was = mode, at = current
    const open_ = !!at && within(at, from)
    try {
      // Renaming rewrites links in other notes, maybe the one being typed in.
      if (!(await leave())) return
      if (open_) {
        current = null; doc = null // no editor may save to the old name while it moves
      }
      let now = from
      try {
        if (to !== from) now = await call(from, to)
        follow(from, now)
        await then(now)
      } finally {
        if (open_) await open(moved(at!, from, now), { m: was })
      }
    } catch (e) { fail(e) }
  }

  const inFolder = (folder: string, path: string) => (folder ? folder + '/' : '') + path.slice(path.lastIndexOf('/') + 1)
  const move = (path: string, folder: string, isFolder: boolean) => relocate(path, inFolder(folder, path), isFolder ? api.renameFolder : api.rename)

  function renameFolder(path: string, typed: string) {
    const name = typed.replace(/[\\/:*?"<>|#^[\]]/g, ' ').replace(/\s+/g, ' ').trim().replace(/^\.+|\.+$/g, '')
    const to = path.slice(0, path.lastIndexOf('/') + 1) + name
    if (name && to !== path) relocate(path, to, api.renameFolder)
  }

  async function removeFolder(path: string) {
    const under = () => !!current && within(current, path)
    try {
      if (under() && !(await leave())) return // the recycle bin gets the latest text
      if (!(await api.trashFolder(path))) return
      forget(path)
      if (under()) { current = null; doc = null; mode = 'view' }
      await refresh()
      if (!current && tabs.length && mode === 'view') await open(tabs[tabs.length - 1])
    } catch (e) { fail(e) }
  }

  // "name copy.ext", then "name copy 2.ext", beside the file.
  async function duplicate(path: string) {
    try {
      if (!(await leave())) return
      const d = await api.openDoc(path)
      if (!d.text) throw `${path} can't be duplicated: it isn't readable text, or it is too large`
      const dir = path.slice(0, path.lastIndexOf('/') + 1), file = path.slice(dir.length)
      const ext = file.match(/\.view\.json$/i)?.[0] ?? file.match(/(?<=.)\.[^.]*$/)?.[0] ?? ''
      const have = new Set(cards.map((c) => c.path.toLowerCase()))
      let to = `${dir}${file.slice(0, file.length - ext.length)} copy${ext}`
      for (let i = 2; have.has(to.toLowerCase()); i++) to = `${dir}${file.slice(0, file.length - ext.length)} copy ${i}${ext}`
      if (/\.(md|markdown|view\.json)$/i.test(ext) || isCode(path)) await api.createText(to, d.content)
      else {
        // Pages and drawings can't be written by name: make one, fill it, then name it.
        const made = await api.create(/excalidraw$/i.test(ext) ? 'drawing' : 'page', '', dir.slice(0, -1))
        await api.saveContent(made, d.content, (await api.openDoc(made)).revision)
        await api.rename(made, to)
      }
      await refresh()
      if (!isView(to) && !isCode(to) && d.card.title !== file) {
        // Two files with one title can't be told apart in the list.
        const title = d.card.title + to.slice(dir.length + file.length - ext.length, -ext.length)
        if (/\.(md|markdown)$/i.test(ext)) await retitle(to, d.card.title, title)
        await refresh()
        if (cards.find((c) => c.path === to)?.title !== title) { await api.setTitle(to, title); await refresh() }
      }
      await openFile(to)
    } catch (e) { fail(e) }
  }

  // A first line `# <old title>` follows a rename. No editor holds the file at this point.
  async function retitle(path: string, old: string, name: string) {
    const { content, revision } = await api.openDoc(path)
    const at = frontmatterLength(content), body = content.slice(at)
    const m = body.match(/^(\uFEFF?(?:[ \t]*\r?\n)*)# ([^\r\n]*)/)
    if (m?.[2] === old) await api.saveContent(path, content.slice(0, at) + m[1] + '# ' + name + body.slice(m[0].length), revision)
  }

  async function importFiles() {
    try {
      const ps = await api.importFiles()
      await refresh()
      if (ps?.length) await open(ps[0])
    } catch (e) { fail(e) }
  }

  async function importDropped(paths: string[]) {
    try {
      const ps = await api.importPaths(paths)
      await refresh()
      // Images dropped on a note being written go into the note.
      const note = mode === 'edit' && /\.(md|markdown)$/i.test(current ?? '')
      if (note && editor && ps?.length && ps.every((p) => /\.(png|jpe?g|gif|webp|svg|bmp|avif)$/i.test(p))) { editor.addImages?.(ps); return }
      if (ps?.length) { notice = `Added ${ps.length} ${ps.length === 1 ? 'file' : 'files'}`; await open(ps[0]) }
    } catch (e) { fail(e) }
  }

  async function remove(path: string) {
    try {
      if (current === path && !(await leave())) return // the recycle bin gets the latest text
      if (await api.trash(path)) {
        if (current === path) await closeTab(path)
        if (current === path) { current = null; doc = null }
        forget(path)
        await refresh()
      }
    } catch (e) { fail(e) }
  }

  // Card saves and restores rewrite the open file, so the editor saves first and reloads after.
  async function change(write: () => Promise<unknown>) {
    try {
      if (!(await leave())) return
      await write()
      await refresh()
      await reload()
    } catch (e) { fail(e) }
  }

  // The card form's own write: the editor saves first, the form is not flushed again.
  async function saveCard(card: api.Card) {
    try {
      if (editor && !(await editor.flush())) return false
      await api.saveCard(card)
      await refresh()
      await reload()
      return true
    } catch (e) { fail(e); return false }
  }

  function saved(path: string, content: string, revision: string) {
    if (doc?.card.path === path) { doc.content = content; doc.revision = revision }
    if (error.startsWith("Can't save")) error = '' // it worked this time
    refresh()
  }

  // Once, even when asked twice at the same time: it ends every terminal there is.
  let setting: Promise<api.TerminalSetup> | undefined
  const setUp = async () => { shells ??= await (setting ??= api.terminalSetup().finally(() => (setting = undefined))) }
  async function openTerminal(another = false) {
    try {
      await setUp()
      terminalShown = true
      await tick()
      if (another || !terminals!.count()) terminals!.add()
      else terminals!.focus()
    } catch (e) { fail(e) }
  }
  // Programs run for the person (code, agents, project tasks). Always from a click; see lib/jobs.ts.
  async function run(job: Job) {
    try {
      if ((editor && !(await editor.flush())) || !(await trust!.ask(job.words))) return null
      await setUp()
      terminalShown = true
      await tick()
      return await terminals!.run(job)
    } catch (e) { fail(e); return null }
  }
  serve({ run, trust: () => trust!.ask(), fail })
  function hideTerminal() {
    terminalShown = false
    document.querySelector<HTMLElement>('.stage .cm-content')?.focus()
  }
  const toggleTerminal = () => (terminalShown && terminals?.focused() ? hideTerminal() : openTerminal())
  // Programs still running in a terminal are worth one warning before they are ended.
  let endWarned = '', warnedAt = 0
  async function mayEnd(again: string) {
    const names = [...new Set((shells ? await api.terminalBusy().catch(() => []) : []).map((b) => b.name))].join(', ')
    if (!names || (endWarned === again && Date.now() - warnedAt < 15_000)) { endWarned = ''; return true }
    endWarned = again; warnedAt = Date.now()
    error = `${names} is still running in the terminal. ${again} to end it.`
    return false
  }

  // A failed save keeps the window open once; a conflict until it is resolved.
  let closeWarned = false
  async function canClose() {
    if (await leave()) return mayEnd('Close Orbis again')
    if (editor?.conflicted()) { closeWarned = false; return false }
    if (closeWarned) return mayEnd('Close Orbis again')
    closeWarned = true
    error = `${error} Not saved. Close again to discard your changes.`
    return false
  }

  // Another folder: save, drop everything on screen, then start over on the new vault.
  async function openFolder(path: string | null) {
    try {
      if (!(await leave()) || !(await mayEnd('Open the folder again'))) return
      if ((await api.openFolder(path)) === null) return
      restored = false
      current = null; doc = null
      await tick()
      location.reload()
    } catch (e) { fail(e) }
  }

  async function exportZip() {
    try { if (!(await leave())) return; const p = await api.exportZip(); if (p) notice = `Exported to ${p}` } catch (e) { fail(e) }
  }

  async function importZip() {
    try {
      if (!(await leave())) return
      const r = await api.importZip()
      if (!r) return
      await refresh()
      notice = `Imported ${r.added} files` + (r.unchanged ? `, ${r.unchanged} already here` : '') +
        (r.renamed?.length ? `. Kept both versions of ${r.renamed.length}: ${r.renamed.join(', ')}` : '') +
        (r.skipped?.length ? `. Left out ${r.skipped.length} with names this computer can't use: ${r.skipped.join(', ')}` : '')
    } catch (e) { fail(e) }
  }

  const reveal = (p: string | null) => api.reveal(p).catch(fail)

  // Makes a file that may already exist, then opens it.
  async function openMade(make: () => Promise<string>, m: Mode) {
    try {
      if (!(await leave())) return
      const p = await make()
      await refresh()
      await open(p, { m })
    } catch (e) { fail(e) }
  }
  const openView = (kind: View['view'], folder = sidebar?.folderForNew() ?? '') => openMade(() => makeView(kind, folder), 'view')
  const openDaily = () => openMade(() => daily(cards), 'edit')
  const openTemplate = (t: string) => openMade(() => fromTemplate(cards, t, sidebar?.folderForNew() ?? 'notes'), 'edit')
  const newTemplate = () => openMade(async () => {
    const path = 'templates/Untitled template.md'
    await api.createText(path, '# {{title}}\n\nWritten on {{date}}.\n')
    return path
  }, 'edit')

  let policy = $state(0) // counts changes of the setting, so an open page is loaded again under it
  let blockExternal = $state(read('orbis-block-external') === 'on')
  $effect(() => {
    store('orbis-block-external', blockExternal ? 'on' : 'off')
    api.setBlockExternal(blockExternal).then(() => policy++, fail)
  })

  // A link to a note that isn't there yet offers to write it, next to the note that asked.
  let missing = $state<{ name: string; from: string } | null>(null)
  function openWiki(name: string) {
    const hit = findFile(cards, current ?? '', name)
    if (hit) open(hit, { m: 'view' })
    else missing = { name, from: current ?? '' }
  }

  async function createMissing() {
    if (!missing) return
    const parts = missing.name.replace(/\.md$/i, '').split('/').filter((p) => p && p !== '.' && p !== '..')
    const title = parts.pop()
    const folder = [...missing.from.split('/').slice(0, -1), ...parts].join('/')
    missing = null
    if (!title) return
    try {
      if (!(await leave())) return
      let p = await api.create('note', title, folder)
      // The file takes the name the link used, so the link finds it.
      const wanted = `${folder ? folder + '/' : ''}${title}.md`
      if (p !== wanted) p = await api.rename(p, wanted).catch(() => p)
      await refresh()
      await open(p, { m: 'edit' })
    } catch (e) { fail(e) }
  }

  const canPresent = $derived(!!doc?.text && /\.(md|markdown|html?)$/i.test(doc.card.path))

  const commands = $derived<Command[]>([
    { label: 'New note', icon: 'note', hint: `${modKey} N`, run: () => create('note') },
    { label: 'New drawing', icon: 'drawing', run: () => create('drawing') },
    { label: 'New HTML page', icon: 'page', run: () => create('page') },
    { label: 'New code file', icon: 'file', run: () => sidebar?.newFolder(undefined, true) },
    ...(current ? [{ label: pins.includes(current) ? 'Unpin this file' : 'Pin this file', icon: 'file' as const, run: () => togglePin(current!) }] : []),
    ...(back >= 0 ? [{ label: 'Go back', icon: 'undo' as const, hint: os === 'mac' ? '⌘ [' : 'Alt ←', run: () => go(-1) }] : []),
    ...(forward >= 0 ? [{ label: 'Go forward', icon: 'chevron' as const, hint: os === 'mac' ? '⌘ ]' : 'Alt →', run: () => go(1) }] : []),
    { label: 'Show or hide the terminal', icon: 'terminal', words: 'shell console command line powershell bash', hint: 'Ctrl `', run: toggleTerminal },
    { label: 'New terminal', icon: 'terminal', words: 'shell console command line powershell bash', hint: 'Ctrl Shift `', run: () => openTerminal(true) },
    { label: 'Open another folder', icon: 'folder', run: () => openFolder(null) },
    { label: 'Bring notes in', icon: 'upload', run: () => bringIn?.show() },
    { label: 'Theme: System', icon: 'settings', words: 'settings preferences', run: () => (theme = '') },
    { label: 'Theme: Light', icon: 'settings', words: 'settings preferences', run: () => (theme = 'light') },
    { label: 'Theme: Dark', icon: 'settings', words: 'settings preferences', run: () => (theme = 'dark') },
    { label: 'Focus mode', icon: 'panel', hint: `${modKey} .`, run: () => (focusMode = !focusMode) },
    { label: 'Larger text', icon: 'settings', words: 'font zoom settings preferences', hint: `${modKey} =`, run: () => resize(0.1) },
    { label: 'Smaller text', icon: 'settings', words: 'font zoom settings preferences', hint: `${modKey} -`, run: () => resize(-0.1) },
    { label: 'Normal text size', icon: 'settings', words: 'font zoom settings preferences', hint: `${modKey} 0`, run: () => resize(0) },
    { label: 'Keyboard shortcuts', icon: 'settings', words: 'settings preferences help', hint: `${modKey} /`, run: () => shortcuts?.show() },
    { label: 'Find and replace in all notes', icon: 'search', hint: `${modKey} Shift F`, run: () => setMode('find') },
    { label: 'Show all tags', icon: 'tag', run: () => setMode('tags') },
    { label: 'Show all tasks', icon: 'task', run: () => setMode('tasks') },
    { label: 'Show Git changes', icon: 'git', words: 'commit branch diff source control', run: () => setMode('git') },
    ...runActions(doc),
    ...agentActions(),
    { label: 'Show connections', icon: 'graph', hint: `${modKey} G`, run: () => setMode('orbit') },
    ...(canPresent ? [{ label: 'Present this document', icon: 'present' as const, hint: 'F5', run: present }] : []),
    ...(doc?.card.type === 'note' && doc.text ? ([['Export as PDF', 'pdf'], ['Export slides as PDF', 'slides'], ['Export as HTML', 'html']] as const)
      .map(([label, kind]) => ({ label, icon: 'file' as const, words: 'export download', run: () => exportAs(kind) })) : []),
    { label: 'Connect an agent', icon: 'plus', run: () => connect?.showModal() },
    { label: 'Open today’s note', icon: 'note', words: 'daily journal', hint: `${modKey} D`, run: openDaily },
    ...templates(cards).map((t) => ({ label: `New from template: ${t.path.slice('templates/'.length, -3)}`, icon: 'note' as const, run: () => openTemplate(t.path) })),
    ...(templates(cards).length ? [] : [{ label: 'New template', icon: 'note' as const, run: newTemplate }]),
    { label: 'Export everything as a zip', icon: 'file', words: 'export download backup', run: exportZip },
    { label: 'Import a zip', icon: 'upload', run: importZip },
    { label: 'New table view', icon: 'file', run: () => openView('table') },
    { label: 'New board view', icon: 'file', run: () => openView('board') },
    { label: 'New calendar view', icon: 'file', run: () => openView('calendar') },
    { label: `Block external loads in HTML pages: ${blockExternal ? 'on' : 'off'}`, icon: 'settings', words: 'settings preferences', run: () => (blockExternal = !blockExternal) },
    ...(memoryMode ? [{ label: 'Memory', icon: 'file' as const, run: () => setMode('memory') }] : []),
  ])

  // The same program and folder, written the way each agent wants it.
  const setups = $derived.by(() => {
    const m = agentCmd.match(/-- "?(.+?)"? mcp(?: -root "?(.*?)"?)?$/)
    const exe = m?.[1] ?? 'orbis'
    const args = ['mcp', '-root', m?.[2] ?? info?.root ?? '']
    const json = JSON.stringify({ mcpServers: { orbis: { command: exe, args } } }, null, 2)
    return [
      { name: 'Claude Code', hint: 'Run this once in a terminal.', text: agentCmd },
      { name: 'Claude Desktop', hint: 'Add to claude_desktop_config.json.', text: json },
      { name: 'Cursor', hint: 'Add to .cursor/mcp.json.', text: json },
      { name: 'Codex', hint: 'Add to ~/.codex/config.toml.', text: `[mcp_servers.orbis]\ncommand = ${JSON.stringify(exe)}\nargs = ${JSON.stringify(args)}` },
    ]
  })
  let setup = $state(0)
  let copied = $state('')
  async function copy(what: string, text: string) {
    try { await navigator.clipboard.writeText(text); copied = what } catch (e) { fail(e) }
  }
  // The newest file an agent changed (unreviewed) or made: a sign the connection works.
  const lastAgent = $derived.by(() => {
    const made = cards.find((c) => c.created_by && c.created_by !== 'human')
    const seen = [...changes.slice(0, 1).map((c) => ({ by: c.by, at: c.at })), ...(made ? [{ by: made.created_by!, at: made.updated }] : [])]
    return seen.sort((a, b) => Date.parse(b.at) - Date.parse(a.at))[0]
  })

  onMount(() => {
    api.folderInfo().then(async (i) => {
      await refresh()
      info = i
      let last: { tabs?: string[]; active?: string | null } = {}
      try { last = JSON.parse(read(`orbis-tabs:${i.root}`) || '{}') } catch {}
      const have = new Set(cards.map((c) => c.path))
      try { pins = JSON.parse(read(`orbis-pins:${i.root}`) || '[]') } catch {}
      // Anything opened while the list loaded stays.
      tabs = [...new Set([...(last.tabs ?? []).filter((p) => have.has(p)), ...tabs])]
      if (!current && last.active && have.has(last.active)) await open(last.active)
      restored = true
    }).catch(fail)
    api.agentCommand().then((c) => (agentCmd = c))
    api.memoryMode().then((m) => (memoryMode = m))
    const off = api.onVaultChanged(async (paths) => {
      await refresh()
      if (current && (!paths.length || paths.includes(current))) await reload()
    })
    const offClose = api.onClose(canClose, () => !!editor?.unsaved() || !!cardPanel?.unsaved())
    const offDrop = isTauri()
      ? getCurrentWebview().onDragDropEvent((e) => {
          const p = e.payload
          dropping = p.type === 'enter' || p.type === 'over'
          if (p.type === 'drop' && p.paths.length) importDropped(p.paths)
        })
      : null
    const keys = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return // the editor or a menu has used it
      const mod = isMod(e), k = e.key.toLowerCase()
      if (presenting || document.querySelector('dialog[open]')) {
        if (mod && k === 'k') { e.preventDefault(); palette = false }
        return
      }
      if (mod && k === 'k') { e.preventDefault(); palette = true }
      else if (mod && e.shiftKey && k === 'f') { e.preventDefault(); setMode('find') }
      else if (mod && k === 'n') { e.preventDefault(); create('note') }
      else if (mod && k === 'd') { e.preventDefault(); openDaily() }
      else if (mod && k === 'w') { e.preventDefault(); if (current) closeTab(current) }
      else if (e.ctrlKey && e.key === 'Tab') { e.preventDefault(); cycle(e.shiftKey ? -1 : 1) }
      else if (mod && k === 'e' && doc?.text && !drawing && !code) { e.preventDefault(); toggleMode('edit') }
      else if (mod && k === 'g') { e.preventDefault(); toggleMode('orbit') }
      else if (e.key === 'F5' && current) { e.preventDefault(); present() }
      else if (e.key === 'Escape' && narrow && over) { e.preventDefault(); togglePanel() }
    }
    window.addEventListener('keydown', keys)
    // Resizing must not take away a form with unsaved typing in it.
    const resized = () => {
      const dirty = !!cardPanel?.unsaved()
      if (small.matches) over = dirty
      else if (dirty) panel = true
      narrow = small.matches
    }
    small.addEventListener('change', resized)
    // Before the editor sees them: Mod+/ there would wrap the line in a comment.
    const early = (e: KeyboardEvent) => {
      // Back and forward. On a Mac, Alt+arrows move by word, so it is ⌘[ and ⌘] there.
      const by = os === 'mac'
        ? (e.metaKey && !e.altKey && !e.ctrlKey && !e.shiftKey ? (e.key === '[' ? -1 : e.key === ']' ? 1 : 0) : 0)
        : (e.altKey && !e.metaKey && !e.ctrlKey && !e.shiftKey ? (e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0) : 0)
      if (by && !presenting && !document.querySelector('dialog[open]') && !(e.target as HTMLElement).closest?.(os === 'mac' ? '.excalidraw, .cm-editor, .xterm' : '.excalidraw, .xterm')) { // ⌘[ and ⌘] indent in the editor
        e.preventDefault()
        e.stopPropagation()
        go(by)
        return
      }
      if (e.ctrlKey && !e.altKey && !e.metaKey && (e.code === 'Backquote' || e.key === '`') && !presenting && !document.querySelector('dialog[open]')) {
        e.preventDefault(); e.stopPropagation()
        if (e.repeat) return
        if (e.shiftKey) openTerminal(true)
        else toggleTerminal()
        return
      }
      if (!isMod(e) || e.altKey || presenting) return
      const k = e.key.toLowerCase()
      if ((k === '/' || k === '_') && (e.target as HTMLElement).closest?.('.xterm')) return // undo, in a shell
      if (k === '/') shortcuts?.show()
      else if (document.querySelector('dialog[open]')) return
      else if (k !== '.' && (e.target as HTMLElement).closest?.('.excalidraw')) return // the canvas has its own zoom
      else if (k === '=' || k === '+') resize(0.1)
      else if (k === '-' || k === '_') resize(-0.1)
      else if (k === '0') resize(0)
      else if (k === '.') focusMode = !focusMode
      else return
      e.preventDefault()
      e.stopPropagation()
    }
    window.addEventListener('keydown', early, true)
    // The mouse's side buttons. Both halves are stopped, or the webview goes through its own history.
    const side = (e: MouseEvent) => {
      if (e.button !== 3 && e.button !== 4) return
      e.preventDefault()
      if (e.type === 'mouseup' && !presenting && !document.querySelector('dialog[open]')) go(e.button === 3 ? -1 : 1)
    }
    window.addEventListener('mousedown', side, true)
    window.addEventListener('mouseup', side, true)
    const links = (e: Event) => {
      const { updated, failed } = (e as CustomEvent<{ updated: string[]; failed: string[] }>).detail
      if (updated.length) notice = `Updated links in ${updated.length} ${updated.length === 1 ? 'note' : 'notes'}`
      if (failed.length) error = `Couldn't update the links in ${failed.join(', ')}`
    }
    window.addEventListener('orbis:links', links)
    return () => { small.removeEventListener('change', resized); off(); offClose(); offDrop?.then((f) => f()); window.removeEventListener('keydown', keys); window.removeEventListener('keydown', early, true); window.removeEventListener('mousedown', side, true); window.removeEventListener('mouseup', side, true); window.removeEventListener('orbis:links', links) }
  })

  const crumb = $derived(doc ? [...doc.card.path.split('/').slice(0, -1), doc.card.title].join(' / ') : '')
</script>

<div class="app" class:focus={focusMode}>
  <Titlebar {tabs} {current} {home} {cards} onhome={goHome} onselect={(p) => open(p)} onclose={closeTab}
    canBack={back >= 0} canForward={forward >= 0} onstep={go} />

  <Sidebar bind:this={sidebar} {cards} {folders} {changed} {current} {info} {theme} memory={!!memoryMode}
    onopen={openFile} onnew={create} onnewfolder={createFolder} onnewfile={createFile} onimport={importFiles} onrename={rename} ontrash={remove}
    onreveal={reveal} onview={openView} ontoday={openDaily} onfromtemplate={openTemplate} onexportfile={(p, kind) => exportAs(kind, p)} onsize={resize} {blockExternal} onblock={() => (blockExternal = !blockExternal)} onpalette={() => (palette = true)} onfolder={openFolder} ontheme={(t) => (theme = t)}
    {pins} onpin={togglePin} onmove={move} onrenamefolder={renameFolder} ontrashfolder={removeFolder} onduplicate={duplicate}
    {capture} {captureNote} oncapture={(c) => (capture = c)}
    onexport={exportZip} onimportzip={importZip} onmemory={() => setMode('memory')} onconnect={() => connect?.showModal()} onbring={() => bringIn?.show()} onpane={toggleMode} onterminal={toggleTerminal} />

  <main class="sheet">
    {#if error}<p class="bar error" role="alert"><span>{error}</span><button onclick={() => (error = '')}>Dismiss</button></p>{/if}
    {#if missing && missing.from === current}<p class="bar notice" role="status"><span>No file named “{missing.name}” yet.</span><button onclick={createMissing}>Create it</button><button onclick={() => (missing = null)}>Dismiss</button></p>{/if}
    {#if notice}<p class="bar notice" role="status"><span>{notice}</span><button onclick={() => (notice = '')}>Dismiss</button></p>{/if}

    <div class="body">
      <div class="doc">
        {#if !home}
          <div class="tools">
            {#if mode !== 'view' && mode !== 'edit'}
              <span class="crumb" data-path="">{PANES[mode]}</span>
              <button onclick={() => setMode('view')}>Close</button>
            {:else if doc}
              <span class="crumb" data-path={doc.card.path} title={doc.card.path}>{crumb}</span>
              {#if doc.text && !drawing && !code}<button onclick={() => toggleMode('edit')} title="{modKey}+E">{mode === 'edit' ? 'Read' : 'Edit'}</button>{/if}
            {/if}
            {#if doc && (mode === 'view' || mode === 'edit' || mode === 'orbit')}
              {#if mode === 'edit' && /\.(md|markdown)$/i.test(doc.card.path)}<button aria-pressed={split} onclick={() => (split = !split)}>Side by side</button>{/if}
              <button aria-pressed={mode === 'orbit'} onclick={() => toggleMode('orbit')} title="{modKey}+G">Connections</button>
              {#if drawing || code}<button aria-pressed={focusMode} onclick={() => (focusMode = !focusMode)} title="{modKey} .">Focus</button>{/if}
              <RunButton {doc} />
              {#if canPresent}<button class="primary" onclick={present} title="F5">Present</button>{/if}
              <button class="panel" aria-pressed={panelShown} aria-label="Info panel" title="Info panel" onclick={togglePanel}><Icon name="panel" /></button>
            {/if}
          </div>
        {/if}

        <div class="stage">
          {#if mode === 'find'}
            <Find {cards} onopen={openAt} />
          {:else if mode === 'tags'}
            <Tags {cards} onopen={(p) => open(p, { m: 'view' })} />
          {:else if mode === 'tasks'}
            <Tasks {cards} onopen={openAt} />
          {:else if mode === 'git'}
            <Git onopen={(p) => open(p, { m: 'view' })} />
          {:else if mode === 'memory'}
            <Memory mode={memoryMode} />
          {:else if mode === 'orbit'}
            <Graph focus={current} onopen={(p) => open(p, { m: 'view' })} />
          {:else if drawing}
            {#key doc!.card.path}
              <Draw bind:this={editor} doc={doc!} onsaved={saved} onerror={(e) => (error = e)} onchange={change} />
            {/key}
          {:else if doc && (code || mode === 'edit')}
            {#key doc.card.path}
              <Editor bind:this={editor} {doc} onsaved={saved} onerror={(e) => (error = e)} onchange={change} {split}
                links={{ open: (p) => open(p), wiki: openWiki, external: (u) => api.openExternal(u).catch(fail) }} />
            {/key}
          {:else if doc && isView(doc.card.path)}
            {#key doc.card.path}<ViewPane {doc} onopen={(p) => open(p, { m: 'view' })} onerror={fail} />{/key}
          {:else if doc}
            <Viewer {doc} epoch={policy} onchange={change} onopen={(p) => open(p, { m: 'view' })} onwiki={openWiki} onexternal={(u) => api.openExternal(u).catch(fail)} />
          {:else if !current}
            <Home {cards} {changes} onopen={openFile} onnew={() => create('note')} onfolder={() => openFolder(null)} onconnect={() => connect?.showModal()} onimport={importFiles} onbring={() => bringIn?.show()} />
          {/if}
        </div>
      </div>

      {#if panelShown && doc && (mode === 'view' || mode === 'edit') && !isView(doc.card.path)}
        <CardPanel bind:this={cardPanel} {doc} onopen={(p) => open(p, { m: 'view' })} onsave={saveCard} onprop={(key, value) => change(() => api.setProperty(current!, key, value))}
          onrestore={(id) => change(() => api.restore(current!, id))} ondelete={remove} />
      {/if}
    </div>
    {#if shells && info}
      <Terminals bind:this={terminals} shown={terminalShown} setup={shells} scale={textScale} root={info.root} files={cards.map((c) => c.path)}
        onhide={hideTerminal} onfile={openAt} onerror={fail} />
    {/if}
  </main>
</div>

{#if palette}
  <Palette {cards} {commands} onopen={openFile} onclose={() => (palette = false)} />
{/if}

<Shortcuts bind:this={shortcuts} {capture} />

<Trust bind:this={trust} folder={info?.name ?? ''} root={info?.root ?? ''} onerror={fail} />

<BringIn bind:this={bringIn} onfolder={() => openFolder(null)} ondone={refresh} />

<dialog class="connect" bind:this={connect} aria-labelledby="connect-title" onclose={() => (copied = '')}>
  <header>
    <h2 id="connect-title">Connect an agent</h2>
    <button aria-label="Close" onclick={() => connect?.close()}><Icon name="close" /></button>
  </header>
  <p>The agent can then search and read this folder, and every change it makes is marked so you can undo it.</p>
  <div class="which" role="group" aria-label="Agent">
    {#each setups as s, i (s.name)}
      <button aria-pressed={setup === i} onclick={() => { setup = i; copied = '' }}>{s.name}</button>
    {/each}
  </div>
  <p>{setups[setup].hint}</p>
  <pre>{setups[setup].text}</pre>
  <button class="primary" onclick={() => copy('setup', setups[setup].text)}>{copied === 'setup' ? 'Copied' : 'Copy'}</button>
  <p>Then give it the Orbis skill, so it knows how to search, edit and draw here. For Claude Code, save it as ~/.claude/skills/orbis/SKILL.md.</p>
  <button class="other" onclick={() => copy('skill', skill)}>{copied === 'skill' ? 'Copied' : 'Copy skill file'}</button>
  <p class="seen">{lastAgent ? `Last agent change: ${agentName(lastAgent.by)}, ${ago(new Date(lastAgent.at))}.` : 'No agent has changed anything here yet.'}</p>
</dialog>

{#if presenting && doc}
  <Slides {doc} onclose={() => { presenting = false; reload() }} />
{/if}

{#if dropping}
  <div class="drop" role="status"><span><Icon name="upload" />Drop to add to this folder</span></div>
{/if}

<style>
  /* Rows and columns are pinned to the window: without that they grow to the content and nothing can scroll. */
  .app { --side: 248px; display: grid; grid-template-columns: var(--side) minmax(0, 1fr); grid-template-rows: 46px minmax(0, 1fr); height: 100vh; overflow: hidden; background: var(--chrome); }
  .sheet { display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--sheet); border-radius: 12px 0 0 0; overflow: hidden; }
  .body { position: relative; flex: 1; display: flex; min-height: 0; }
  .doc { flex: 1; display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .tools { display: flex; flex: none; align-items: center; gap: 4px; height: 48px; padding: 0 14px 0 22px; font-size: 15px; color: var(--ink-2); }
  .crumb { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tools button { flex: none; }
  .panel { padding: 6px 8px; }
  .stage { flex: 1; min-height: 0; overflow: auto; position: relative; }
  .bar { display: flex; flex: none; align-items: center; gap: var(--s3); margin: 0; padding: 4px 14px 4px 22px; border-bottom: 1px solid var(--line); }
  .bar span { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .error { color: var(--danger); }
  .notice { background: var(--sheet-2); color: var(--ink-2); }

  .connect { width: min(640px, calc(100vw - 32px)); max-height: calc(100vh - 32px); overflow-y: auto; padding: 18px 22px 20px; border: 0; border-radius: 14px; background: var(--sheet); color: var(--ink); box-shadow: 0 18px 60px #17122b66; }
  .connect::backdrop { background: #17122b66; }
  .connect header { display: flex; align-items: center; }
  .connect h2 { flex: 1; margin: 0; font-size: 26px; font-weight: 800; }
  .connect header button { display: flex; padding: 6px; }
  .connect p { margin: 8px 0; color: var(--ink-2); }
  .connect button.other { border: 1px solid var(--line); }
  .connect .seen { margin: 14px 0 0; }
  .which { display: flex; flex-wrap: wrap; gap: 4px; }
  .which button { border: 1.5px solid var(--line); }
  .which button[aria-pressed="true"] { border-color: var(--agent); }
  pre { margin: 0 0 12px; max-height: 40vh; overflow: auto; padding: 12px; border-radius: 10px; background: var(--sheet-2); font: 13px/1.5 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; user-select: all; }

  .drop { position: fixed; inset: 0; z-index: 40; display: grid; place-items: center; padding: 20px; background: #17122b80; pointer-events: none; }
  .drop span { display: flex; align-items: center; gap: 10px; padding: 22px 30px; border: 2.5px dashed var(--agent); border-radius: 14px; background: var(--sheet); font-size: 20px; font-weight: 700; }

  /* Focus mode: the page and nothing else. */
  .app.focus { grid-template-columns: minmax(0, 1fr); }
  .app.focus :global(aside), .app.focus .panel { display: none; }
  .app.focus .sheet { border-radius: 0; }

  @media (max-width: 900px) { .app { --side: 208px; } }
</style>
