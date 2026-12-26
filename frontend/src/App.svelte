<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import { isTauri } from '@tauri-apps/api/core'
  import { getCurrentWebview } from '@tauri-apps/api/webview'
  import * as api from './lib/api'
  import Titlebar from './lib/Titlebar.svelte'
  import Sidebar from './lib/Sidebar.svelte'
  import { LOOKS } from './lib/scene'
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
  import Git, { gitBusy } from './lib/Git.svelte'
  import { stop as stopGit } from './lib/git'
  import Project from './lib/Project.svelte'
  import Update from './lib/Update.svelte'
  import RunButton from './lib/RunButton.svelte'
  import SplitEdge from './lib/SplitEdge.svelte'
  import { companion, restore, type Saved } from './lib/split'
  import { serve, type Job } from './lib/jobs'
  import { followRuns, runActions } from './lib/run.svelte'
  import { agentActions } from './lib/agents.svelte'
  import AgentPanel from './lib/AgentPanel.svelte'
  import { chat, saveWith, waiting as asking, working } from './lib/acp.svelte'
  import { dropPoint, isMod, modKey } from './lib/platform'
  import { agentName, ago, findFile, frontmatterLength } from './lib/changes'
  import skill from '../../docs/agent-skill/SKILL.md?raw'
  import ViewPane from './lib/ViewPane.svelte'
  import { isView, makeView, type View } from './lib/view'
  import { isCode } from './lib/code'
  import { daily, fromTemplate, templates } from './lib/notes'
  import { moved, within } from './lib/tree'
  import { os } from './lib/platform'

  type Mode = 'view' | 'edit' | 'orbit' | 'memory' | 'find' | 'tags' | 'tasks' | 'git' | 'project'
  const PANES = { project: 'Project scripts', git: 'Git', find: 'Find in all files', tags: 'Tags', tasks: 'Tasks', orbit: 'Connections', memory: 'Memory' }
  let cards = $state<api.Card[]>([])
  let folders = $state<string[]>([])
  let changes = $state<api.AgentChange[]>([])
  let info = $state<api.FolderInfo | null>(null)
  let tabs = $state<string[]>([])
  // The page has one side or two. A file is open on one of them at most, so it has one editor and
  // nothing to disagree with. `path` null is Home; `visited` and `spot` are for back and forward;
  // `shows` counts the times a file was opened here, also the one it already had.
  type Side = { id: number; path: string | null; doc: api.Doc | null; mode: Mode; visited: string[]; spot: number; shows: number }
  const newSide = (path: string | null = null, doc: api.Doc | null = null): Side => ({ id: ++sideIds, path, doc, mode: 'view', visited: path ? [path] : [], spot: path ? 0 : -1, shows: 0 })
  let sideIds = 0
  let sides = $state<Side[]>([newSide()])
  let on = $state(1) // the id of the active side: the sidebar, tabs, palette and keys act on it
  let flip = $state(false) // sides[1] is the left one. Moving the elements instead would reload web pages and lose scroll positions.
  let share = $state(0.5) // the left side's part of the width
  let aside = $state(false) // the terminal is the other side, instead of under the page
  let terminalShown = $state(false)
  let waiting = $state(false) // it was there last time, and opens when asked
  const two = $derived(sides.length > 1)
  const now = $derived(sides.find((s) => s.id === on) ?? sides[0])
  const other = $derived(sides.find((s) => s.id !== now.id))
  const isLeft = (s: Side) => (s.id === sides[1]?.id) === flip
  const current = $derived(now.path)
  const doc = $derived(now.doc)
  const mode = $derived(now.mode)
  // Editor, or Draw for a drawing, which takes no pasted images
  let editors = $state<Record<number, (Pick<Editor, 'flush' | 'sync' | 'unsaved' | 'conflicted'> & Partial<Pick<Editor, 'addImages' | 'goto' | 'codeHelp'>>) | null | undefined>>({})
  const editor = $derived(editors[now.id])
  let sidebar = $state<Sidebar>()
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
  const isDrawing = (d: api.Doc | null) => !!d?.text && /\.excalidraw$/i.test(d.card.path)
  const isCodeDoc = (d: api.Doc | null) => !!d?.text && isCode(d.card.path)
  const drawing = $derived(isDrawing(doc))
  const code = $derived(isCodeDoc(doc))
  const terminalBeside = $derived(aside && (terminalShown || waiting))
  // With something beside the page the panel lies over it too, whatever the window's width.
  const tight = $derived(narrow || two || terminalBeside)
  const panelShown = $derived(tight ? over : drawing || code ? widePanel : panel)
  let claude = $state(false) // the agent panel; its chat lives on while it is hidden
  const toggleClaude = () => { claude = !claude; if (claude) focusMode = false }
  /** In a narrow window the panel lies over the page, so it goes when something opens there. */
  const aroundClaude = () => { if (innerWidth <= 1100) claude = false }
  /** Its button gets the keyboard back, or the page where there is no button. */
  async function hideClaude() {
    claude = false
    await tick()
    const button = document.querySelector<HTMLElement>('.tools .ask')
    if (button?.offsetHeight) button.focus()
    else focusPage()
  }
  saveWith(async () => (await saveAll('Nothing was done')) && ((await cardPanel?.flush()) ?? true))
  async function togglePanel() {
    if (claude && innerWidth <= 1500) { claude = false; if (panelShown) return } // it took this one's place
    if (panelShown && !((await cardPanel?.flush()) ?? true)) return
    if (tight) over = !over
    else if (drawing || code) widePanel = !widePanel
    else panel = !panel
  }
  $effect(() => { void current; over = false })
  // Changing between the two must not take away a form with unsaved typing in it.
  $effect.pre(() => {
    const over_ = tight
    untrack(() => {
      const dirty = !!cardPanel?.unsaved()
      if (over_) over = dirty
      else if (dirty) { if (drawing || code) widePanel = true; else panel = true }
    })
  })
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
  let trust = $state<Trust>()
  let update = $state<Update>()
  let theme = $state(read('orbis-theme'))
  let look = $state(read('orbis-look')) // the style; '' is Orbit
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
  $effect(() => {
    document.documentElement.dataset.look = look
    store('orbis-look', look)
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
    if (restored && info) store(`orbis-tabs:${info.root}`, JSON.stringify({
      tabs, active: current, other: other ? { path: other.path, left: isLeft(other) } : null, share, aside, terminal: terminalBeside,
    } satisfies Saved))
  })

  // Pinned files, remembered per folder. A pin whose file is missing is not shown.
  let pins = $state<string[]>([])
  $effect(() => {
    if (restored && info) store(`orbis-pins:${info.root}`, JSON.stringify(pins))
  })
  const togglePin = (path: string) => (pins = pins.includes(path) ? pins.filter((p) => p !== path) : [...pins, path])

  /** The place in the side's `visited` one step back or forward, past deleted files and the one on the other side; -1 if there is none. */
  function step(by: 1 | -1) {
    const { visited, spot } = now
    const on = current === visited[spot] && (mode === 'view' || mode === 'edit')
    // Away from the list's own document (Home, a pane), "back" means return to it.
    for (let i = by < 0 && !on ? spot : spot + by; i >= 0 && i < visited.length; i += by)
      if (!(on && visited[i] === current) && visited[i] !== other?.path && cards.some((c) => c.path === visited[i])) return i
    return -1
  }
  const back = $derived(step(-1)), forward = $derived(step(1))
  function go(by: 1 | -1) {
    const i = by < 0 ? back : forward
    if (i >= 0) open(now.visited[i], { visit: i })
  }

  // Everything that remembers a path follows a rename or move.
  function follow(from: string, to: string) {
    const next = (p: string) => moved(p, from, to)
    tabs = tabs.map(next); pins = pins.map(next)
    followRuns(next)
    for (const s of sides) s.visited = s.visited.map(next)
    for (const p of [...fresh]) if (next(p) !== p) { fresh.delete(p); fresh.add(next(p)) }
    sidebar?.moved(from, to)
  }
  // Forgets what was deleted.
  function forget(gone: string) {
    const stays = (p: string) => !within(p, gone)
    tabs = tabs.filter(stays); pins = pins.filter(stays)
    for (const s of sides) {
      s.spot = s.visited.slice(0, s.spot + 1).filter(stays).length - 1
      s.visited = s.visited.filter(stays)
    }
  }

  const changed = $derived(new Set(changes.map((c) => c.path)))
  const reading = (m: Mode) => m === 'view' || m === 'edit'
  const home = $derived(!current && reading(mode))

  async function refresh() {
    const [c, f, a] = await Promise.all([api.cards(), api.folders(), api.agentChanges()])
    cards = c ?? []; folders = f ?? []; changes = a ?? []
    const have = new Set(cards.map((x) => x.path))
    const stays = (p: string) => have.has(p) || !!sideOf(p)
    if (!tabs.every(stays)) tabs = tabs.filter(stays)
  }
  const fail = (e: unknown) => { error = String(e) }

  const sideOf = (path: string) => sides.find((s) => s.path === path)
  const shown = (s: Side) => sides.some((x) => x.id === s.id)

  // Every way out of an editor goes through here, so typed text is on disk first.
  // "Again" is a new press, not the second event of one press nor the second half of a double click.
  const warned = new Map<string, { press: number; at: number }>()
  let press = 0
  function again(what: string) {
    const first = warned.get(what)
    if (!first) warned.set(what, { press, at: Date.now() })
    return !!first && press !== first.press && Date.now() - first.at > 400
  }
  $effect(() => { void current; warned.clear() }) // it was left
  async function leave(s: Side = now) {
    const typed = (await editors[s.id]?.flush()) ?? true, path = s.path
    if (typed && (s.id !== now.id || ((await cardPanel?.flush()) ?? true))) {
      warned.delete(`card ${path}`); warned.delete(`gone ${path}`)
      return true
    }
    if (!path) return false
    if (cards.some((c) => c.path === path)) {
      if (!typed) {
        if (s.id !== now.id && editors[s.id]?.conflicted()) error = `${path}, on the other side, changed on disk while you were typing. Choose which version to keep there first.`
        return false
      }
      // A card that can't be saved (a read-only note, broken properties) must not lock you in.
      if (again(`card ${path}`)) return true
      if (!error.includes('Leaving again')) error = `${error.replace(/\.$/, '')}. Leaving again discards what you typed in the info panel.`
      return false
    }
    // The file is gone, so there is nowhere to save to: warn once, then let go.
    if (again(`gone ${path}`)) return true
    error = `${path} was removed on disk. Copy your unsaved text; leaving again discards it.`
    return false
  }
  /** For what touches more than one file: both sides are saved, also when one of them can't be. */
  async function leaveAll() {
    let ok = true
    for (const s of [...sides]) if (!(await leave(s))) ok = false
    return ok
  }
  /** Saves both sides without leaving them, so unlike `leaveAll` it never lets typed text go. */
  async function saveAll(otherwise: string) {
    let ok = true
    for (const s of [...sides]) if (!((await editors[s.id]?.flush()) ?? true)) {
      ok = false
      if (editors[s.id]?.conflicted()) error = `${otherwise}: ${s.path} changed on disk while you were typing. Choose which version to keep first.`
    }
    return ok
  }
  let nav = 0

  /** Makes a side the active one. False: the info panel has typing for the other file that can't be saved. */
  async function focusSide(s: Side) {
    if (s.id !== on && cardPanel?.unsaved() && !(await leave())) return false
    if (!shown(s)) return false
    on = s.id
    return true
  }
  /** Something was done on that side. */
  async function from(s: Side, act: () => unknown) { if (await focusSide(s)) await act() }
  // An editor takes the keyboard when it appears; on the side that isn't active it gives it back.
  const keyboard = () => document.activeElement as HTMLElement | null
  async function settle(id: number, had = keyboard()) {
    await tick()
    if (on === id || !sides.some((s) => s.id === id)) return
    keyboard()?.blur()
    on = id
    if (had?.isConnected) had.focus({ preventScroll: true })
  }

  /** Puts a file (null: Home) on a side of its own. What is open now stays, on the other. */
  async function place(path: string | null, left: boolean) {
    const n = ++nav
    const d = path ? await api.openDoc(path) : null
    if (n !== nav || two) return null
    if (path && !tabs.includes(path)) tabs.push(path)
    sides.push(newSide(path, d))
    flip = left
    aside = waiting = false // two sides at most: a terminal goes back under the page
    return sides[1]
  }

  async function beside(path: string, left = false) {
    try {
      const s = sideOf(path)
      if (two) {
        if (s) { if (isLeft(s) !== left) flip = !flip; await focusSide(s) }
        else await from(sides.find((x) => isLeft(x) === left)!, () => open(path))
      } else if (s) {
        // The open file itself moves over. The one before it comes back in its place, or Home to pick one from.
        const had = keyboard()
        const mate = companion(path, now.visited, tabs, (p) => cards.some((c) => c.path === p))
        const made = await place(mate, !left)
        if (made && !mate) await focusSide(made)
        else if (made) await settle(s.id, had)
      } else {
        const made = await place(path, left)
        if (made) await focusSide(made)
      }
    } catch (e) { fail(e) }
  }
  /** From a menu: to the side that isn't active. A file in sight stays where it is. */
  function toSide(path: string) {
    const s = two && sideOf(path)
    if (s) focusSide(s)
    else beside(path, !!other && isLeft(other))
  }

  /** Takes a side away and gives the other the whole width; the only one shows Home. Save first. */
  function drop(s: Side) {
    if (!shown(s)) return
    if (!two) { now.path = null; now.doc = null; now.mode = 'view'; return }
    sides = sides.filter((x) => x.id !== s.id)
    delete editors[s.id]
    if (on === s.id) on = sides[0].id
    flip = false
  }
  async function closeSide(s: Side = now) {
    if (!(await leave(s))) return false
    const left = s.path, was = two
    drop(s)
    if (was) await focusPage() // what had the keyboard is gone
    nameNew(left)
    return true
  }

  // A note made here is untitled.md until it is left for the first time; then its file takes the title.
  const fresh = new Set<string>()
  async function nameNew(path: string | null) {
    if (!path || !fresh.has(path)) return
    fresh.delete(path)
    for (const s of sides) if (!((await editors[s.id]?.flush()) ?? true)) return // a rename rewrites links, maybe there
    if (sideOf(path)) { fresh.add(path); return } // back again already
    try {
      const { title } = (await api.openDoc(path)).card
      const name = title.replace(/[\\/:*?"<>|#^[\]]/g, ' ').replace(/\s+/g, ' ').trim().replace(/^\.+|\.+$/g, '').slice(0, 80).trim()
      if (!name || /^untitled/i.test(name)) return
      const now = await api.rename(path, path.slice(0, path.lastIndexOf('/') + 1) + name + '.md')
      follow(path, now)
      await refresh()
    } catch {} // a file by that name exists: it stays untitled.md, with its own title
  }

  async function open(path: string, { m, newTab = false, visit, side = now }: { m?: Mode; newTab?: boolean; visit?: number; side?: Side } = {}) {
    const n = ++nav
    try {
      const there = sideOf(path)
      if (there && there.id !== side.id) {
        // On screen already, on the other side: go there, and leave it as it is.
        if (!(await focusSide(there)) || n !== nav) return
        side = there; visit = undefined
        if (m !== 'edit') m = reading(there.mode) ? there.mode : 'view'
      }
      m ??= side.mode === 'edit' && /\.(md|markdown|txt)$/i.test(path) ? 'edit' : 'view'
      if (!(await leave(side))) return
      const d = await api.openDoc(path)
      if (!(await leave(side)) || n !== nav || !shown(side)) return // typed while it loaded
      const left = side.path
      if (!tabs.includes(path)) {
        const i = left ? tabs.indexOf(left) : -1
        if (i >= 0 && !newTab) tabs[i] = path // a plain click reuses the active tab
        else tabs.push(path)
      }
      side.doc = d
      side.path = path
      if (visit !== undefined) side.spot = visit
      else if (side.visited[side.spot] !== path) { side.visited = [...side.visited.slice(0, side.spot + 1), path]; side.spot = side.visited.length - 1 }
      side.mode = m === 'edit' && (!d.text || isCode(path)) ? 'view' : m // code has one view, and it can be typed in
      side.shows++
      error = ''
      if (left !== path) nameNew(left)
      if (on !== side.id) await settle(on)
    } catch (e) { fail(e) }
  }
  const openFile = (path: string, newTab = false) => open(path, { m: other?.path === path ? undefined : mode === 'edit' && (path === current || /\.(md|markdown|txt)$/i.test(path)) ? mode : 'view', newTab })

  async function goHome() {
    if (other && !other.path && reading(other.mode)) return focusSide(other)
    const n = ++nav, s = now
    if (!(await leave(s)) || n !== nav) return false
    const left = s.path
    s.path = null; s.doc = null; s.mode = 'view'
    nameNew(left)
    return true
  }

  async function closeTab(path: string) {
    const s = sideOf(path)
    if (!s || (two && (await closeSide(s)))) { tabs = tabs.filter((p) => p !== path); return }
    if (two) return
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
    else now.mode = m
  }
  const toggleMode = (m: Mode) => setMode(mode === m ? 'view' : m)

  async function openAt(path: string, line: number, column?: number) {
    await open(path, { m: 'edit' })
    await tick()
    if (current === path) editor?.goto?.(line, column)
  }

  // Where code help says something is defined; false if this folder doesn't list it. Servers may write
  // a name in another letter case than the disk has, and tabs go by the disk's.
  function openDefinition(path: string, line: number, column: number) {
    const low = path.toLowerCase(), card = cards.find((c) => c.path === path) ?? cards.find((c) => c.path.toLowerCase() === low)
    if (card) openAt(card.path, line, column)
    return !!card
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

  // Re-read an open file after it may have changed; its editor decides what to keep.
  async function reload(s: Side) {
    const p = s.path, ed = editors[s.id]
    if (!p) return
    try {
      const d = ed ? await ed.sync() : await api.openDoc(p)
      if (d && s.path === p) s.doc = d
    } catch (e) {
      if (s.path !== p || !shown(s)) return
      if (cards.some((c) => c.path === p)) fail(e)
      else if (ed?.unsaved() || (s.id === now.id && cardPanel?.unsaved())) error = `${p} was removed on disk. Your unsaved text is still here; copy it before leaving.`
      else { s.path = null; s.doc = null; if (two && reading(s.mode)) drop(s); tabs = tabs.filter((t) => t !== p) }
    }
  }
  const reloadAll = () => Promise.all([...sides].map(reload))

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
    try {
      // Renaming rewrites links in other notes, maybe the ones being typed in.
      if (!(await leaveAll())) return
      const held = sides.filter((s) => s.path && within(s.path, from)).map((s) => ({ side: s, at: s.path!, m: s.mode }))
      for (const { side } of held) { side.path = null; side.doc = null } // no editor may save to the old name while it moves
      let now = from
      error = ''
      try {
        if (to !== from) now = await call(from, to)
        follow(from, now)
        await then(now)
      } finally {
        const said = error // what the move couldn't do; opening clears it
        for (const { side, at, m } of held) if (shown(side)) await open(moved(at, from, now), { m, side })
        error = [said, error].filter(Boolean).join('. ')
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
    const under = () => sides.filter((s) => s.path && within(s.path, path))
    try {
      for (const s of under()) if (!(await leave(s))) return // the recycle bin gets the latest text
      if (!(await api.trashFolder(path))) return
      forget(path)
      for (const s of under()) drop(s)
      await refresh()
      if (!current && tabs.length && mode === 'view') await open(tabs[tabs.length - 1])
    } catch (e) { fail(e) }
  }

  // "name copy.ext", then "name copy 2.ext", beside the file.
  async function duplicate(path: string) {
    try {
      if (!(await leaveAll())) return
      const d = await api.openDoc(path)
      if (!d.text) throw `${path} can’t be duplicated here. ${api.WHY[d.why ?? 'binary'][0]} You can copy it outside Orbis instead.`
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

  // What is dropped goes to the side it was dropped on.
  const sideAt = (el: Element | null | undefined) => { const id = el?.closest<HTMLElement>('[data-side]')?.dataset.side; return sides.find((s) => String(s.id) === id) }
  async function dropped(paths: string[], x: number, y: number) {
    press++
    const s = sideAt(document.elementFromPoint(x, y))
    if (!s || (await focusSide(s))) await importDropped(paths)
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
      const s = sideOf(path)
      if (s && !(await leave(s))) return // the recycle bin gets the latest text
      if (await api.trash(path)) {
        if (!two && current === path) await closeTab(path)
        const still = sideOf(path)
        if (still) drop(still)
        forget(path)
        await refresh()
      }
    } catch (e) { fail(e) }
  }

  // Card saves and restores rewrite a side's file, so its editor saves first and reloads after.
  const change = (s: Side) => async (write: () => Promise<unknown>) => {
    try {
      if (!(await leave(s))) return
      await write()
      await refresh()
      await reloadAll()
    } catch (e) { fail(e) }
  }

  // The path is taken now: by the time the text is saved the other side may be the active one.
  function cardChange(write: (path: string) => Promise<unknown>) { const path = current!; change(now)(() => write(path)) }

  // A property still being typed when its file is left. Part of leaving, so nothing is flushed again.
  async function saveProperty(path: string, key: string, value: api.Value) {
    try { await api.setProperty(path, key, value); return true } catch (e) { fail(e); return false }
  }

  // The card form's own write: the editor saves first, the form is not flushed again.
  async function saveCard(card: api.Card) {
    try {
      if (editor && !(await editor.flush())) return false
      await api.saveCard(card)
      worked()
      await refresh()
      await reloadAll()
      return true
    } catch (e) { fail(e); return false }
  }

  /** What fails after a save that worked is worth its own warning. */
  function worked() { closeWarned = false; warned.clear() }

  function saved(path: string, content: string, revision: string) {
    const d = sideOf(path)?.doc
    if (d) { d.content = content; d.revision = revision }
    if (error.startsWith("Can't save")) error = '' // it worked this time
    worked()
    refresh()
  }

  // Once, even when asked twice at the same time: it ends every terminal there is.
  let setting: Promise<api.TerminalSetup> | undefined
  const setUp = async () => { shells ??= await (setting ??= api.terminalSetup().finally(() => (setting = undefined))) }
  async function showTerminal() {
    await setUp()
    terminalShown = true
    waiting = false
  }
  async function openTerminal(another = false) {
    try {
      await showTerminal()
      await tick()
      if (another || !terminals!.count()) terminals!.add()
      else terminals!.focus()
    } catch (e) { fail(e) }
  }
  // Programs run for the person (code, agents, project tasks). Always from a click; see lib/jobs.ts.
  async function run(job: Job) {
    try {
      if (!(await saveAll('Nothing was run')) || !(await trust!.ask(job.words))) return null
      aroundClaude()
      await showTerminal()
      await tick()
      return await terminals!.run(job)
    } catch (e) { fail(e); return null }
  }
  serve({ run, trust: (words) => trust!.ask(words), fail })
  function hideTerminal() {
    terminalShown = false
    document.querySelector<HTMLElement>('.doc.on .cm-content')?.focus()
  }
  /** Between under the page and beside it. Only its place changes, so what runs in it goes on. */
  async function moveTerminal(to = !aside) {
    if (to && other && !(await closeSide(other))) return
    aside = to
    await openTerminal()
  }
  const toggleTerminal = () => (terminalShown && terminals?.focused() ? hideTerminal() : openTerminal())
  // Programs still running in a terminal are worth one warning before they are ended.
  let endWarned = '', warnedAt = 0
  // An update restarts Orbis: first, typed text goes to disk and running programs get a warning.
  const beforeUpdate = async () => (await leaveAll()) && mayEnd('Click Restart to install again')
  async function mayEnd(again: string) {
    const busy = (shells ? await api.terminalBusy().catch(() => []) : []).map((b) => b.name)
    const names = [...new Set([...busy, ...(working() ? ['Claude Code'] : []), ...(gitBusy() ? ['Git'] : [])])].join(', ')
    if (!names || (endWarned === again && Date.now() - warnedAt < 15_000)) {
      endWarned = ''
      if (gitBusy()) { // stopped by us, it leaves no lock behind
        await stopGit().catch(() => {})
        for (let i = 0; gitBusy() && i < 50; i++) await new Promise((r) => setTimeout(r, 100))
      }
      return true
    }
    endWarned = again; warnedAt = Date.now()
    error = `${names} is still running${busy.length && !working() && !gitBusy() ? ' in the terminal' : ''}. ${again} to end it.`
    return false
  }

  // A failed save keeps the window open once; a conflict until it is resolved.
  let closeWarned = false
  async function canClose() {
    if (update?.installing()) return false // it restarts by itself
    if (await leaveAll()) return mayEnd('Close Orbis again')
    if (sides.some((s) => editors[s.id]?.conflicted())) { closeWarned = false; return false }
    if (closeWarned) return mayEnd('Close Orbis again')
    closeWarned = true
    error = `${error} Not saved. Close again to discard your changes.`
    return false
  }

  // Another folder: save, drop everything on screen, then start over on the new vault.
  async function openFolder(path: string | null) {
    try {
      if (!(await leaveAll()) || !(await mayEnd('Open the folder again'))) return
      if ((await api.openFolder(path)) === null) return
      restored = false
      sides = [newSide()]; on = sides[0].id
      await tick()
      location.reload()
    } catch (e) { fail(e) }
  }

  async function exportZip() {
    try { if (!(await leaveAll())) return; const p = await api.exportZip(); if (p) notice = `Exported to ${p}` } catch (e) { fail(e) }
  }

  async function importZip() {
    try {
      if (!(await leaveAll())) return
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

  const codeHelp = $derived(code ? editor?.codeHelp?.() : null)
  const commands = $derived<Command[]>([
    { label: 'New note', icon: 'note', hint: `${modKey} N`, run: () => create('note') },
    { label: 'New drawing', icon: 'drawing', run: () => create('drawing') },
    { label: 'New HTML page', icon: 'page', run: () => create('page') },
    { label: 'New code file', icon: 'file', run: () => sidebar?.newFolder(undefined, true) },
    ...(current ? [{ label: pins.includes(current) ? 'Unpin this file' : 'Pin this file', icon: 'file' as const, run: () => togglePin(current!) }] : []),
    ...(back >= 0 ? [{ label: 'Go back', icon: 'undo' as const, hint: os === 'mac' ? '⌘ [' : 'Alt ←', run: () => go(-1) }] : []),
    ...(forward >= 0 ? [{ label: 'Go forward', icon: 'chevron' as const, hint: os === 'mac' ? '⌘ ]' : 'Alt →', run: () => go(1) }] : []),
    ...(codeHelp ? [{ label: codeHelp.on ? 'Turn off code help' : 'Turn on code help', icon: 'file' as const, words: 'autocomplete completion errors definition language server', run: codeHelp.toggle }] : []),
    { label: 'Show or hide the terminal', icon: 'terminal', words: 'shell console command line powershell bash', hint: 'Ctrl `', run: toggleTerminal },
    { label: 'New terminal', icon: 'terminal', words: 'shell console command line powershell bash', hint: 'Ctrl Shift `', run: () => openTerminal(true) },
    { label: aside ? 'Terminal to the bottom' : 'Terminal to the side', icon: 'split', words: 'split view shell console beside', run: () => moveTerminal() },
    ...(two ? [
      { label: 'Go to the other side', icon: 'split' as const, words: 'split view', hint: 'F6', run: otherSide },
      { label: 'Close this side', icon: 'close' as const, words: 'split view', run: () => closeSide() },
    ] : current ? [{ label: 'Open to the side', icon: 'split' as const, words: 'split view two files beside', run: () => beside(current!) }] : []),
    { label: 'Open another folder', icon: 'folder', run: () => openFolder(null) },
    { label: 'Bring notes in', icon: 'upload', run: () => bringIn?.show() },
    ...LOOKS.map(([v, name]) => ({ label: `Style: ${name}`, icon: 'settings' as const, words: 'theme colours fonts settings preferences', run: () => (look = v) })),
    { label: 'Theme: System', icon: 'settings', words: 'settings preferences', run: () => (theme = '') },
    { label: 'Theme: Light', icon: 'settings', words: 'settings preferences', run: () => (theme = 'light') },
    { label: 'Theme: Dark', icon: 'settings', words: 'settings preferences', run: () => (theme = 'dark') },
    { label: 'Focus mode', icon: 'panel', hint: `${modKey} .`, run: () => (focusMode = !focusMode) },
    { label: 'Larger text', icon: 'settings', words: 'font zoom settings preferences', hint: `${modKey} =`, run: () => resize(0.1) },
    { label: 'Smaller text', icon: 'settings', words: 'font zoom settings preferences', hint: `${modKey} -`, run: () => resize(-0.1) },
    { label: 'Normal text size', icon: 'settings', words: 'font zoom settings preferences', hint: `${modKey} 0`, run: () => resize(0) },
    { label: 'Keyboard shortcuts', icon: 'settings', words: 'settings preferences help', hint: `${modKey} /`, run: () => shortcuts?.show() },
    { label: 'Find and replace in all files', icon: 'search', hint: `${modKey} Shift F`, run: () => setMode('find') },
    { label: 'Show all tags', icon: 'tag', run: () => setMode('tags') },
    { label: 'Show all tasks', icon: 'task', run: () => setMode('tasks') },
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
    { label: 'Show Git changes', icon: 'git', words: 'commit branch diff source control', run: () => setMode('git') },
    ...runActions(doc),
    { label: 'Project scripts and preview', icon: 'run', words: 'npm pnpm yarn bun cargo make go dev server localhost website', run: () => setMode('project') },
    ...agentActions(),
    { label: 'Ask Claude', icon: 'chat', words: 'agent panel chat claude code', run: () => { claude = false; tick().then(toggleClaude) } },
    { label: `Block external loads in HTML pages: ${blockExternal ? 'on' : 'off'}`, icon: 'settings', words: 'settings preferences', run: () => (blockExternal = !blockExternal) },
    ...(memoryMode ? [{ label: 'Memory', icon: 'file' as const, run: () => setMode('memory') }] : []),
    ...(update?.commands() ?? []),
  ])

  async function otherSide() { if (other && (await focusSide(other))) await focusPage() }
  /** Gives the keyboard to the active side. */
  async function focusPage() {
    await tick()
    const it = document.querySelector<HTMLElement>('.doc.on')
    ;(it?.querySelector<HTMLElement>('.cm-content') ?? it?.querySelector<HTMLElement>('.stage'))?.focus({ preventScroll: true })
  }

  // A tab dragged over the page: the half it would open in.
  let area = $state<HTMLElement>()
  let half = $state<'left' | 'right' | null>(null)
  function overPage(x: number, y: number) {
    const b = area!.getBoundingClientRect()
    half = x < b.left || x > b.right || y < b.top || y > b.bottom ? null : x < b.left + b.width / 2 ? 'left' : 'right'
  }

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
      const last = restore(read(`orbis-tabs:${i.root}`) || '{}', new Set(cards.map((c) => c.path)))
      try { pins = JSON.parse(read(`orbis-pins:${i.root}`) || '[]') } catch {}
      // Anything opened while the list loaded stays.
      tabs = [...new Set([...last.tabs, ...tabs])]
      share = last.share
      if (!current) {
        if (last.active) await open(last.active)
        if (last.other && current === last.active && !two) {
          const was = on, had = keyboard()
          await place(last.other.path, last.other.left).catch(() => {}) // unreadable by now: one side will do
          await settle(was, had)
        }
      }
      // Only its place: a shell starts when the person asks.
      if (!two && !terminalShown) { aside = last.aside; waiting = last.terminal }
      restored = true
    }).catch(fail)
    api.agentCommand().then((c) => (agentCmd = c))
    api.memoryMode().then((m) => (memoryMode = m))
    const off = api.onVaultChanged(async (paths) => {
      await refresh()
      await Promise.all(sides.filter((s) => s.path && (!paths.length || paths.includes(s.path))).map(reload))
    })
    const offClose = api.onClose(canClose, () => sides.some((s) => editors[s.id]?.unsaved()) || !!cardPanel?.unsaved())
    const offDrop = isTauri()
      ? getCurrentWebview().onDragDropEvent((e) => {
          const p = e.payload
          dropping = p.type === 'enter' || p.type === 'over'
          if (p.type === 'drop' && p.paths.length) dropped(p.paths, ...dropPoint(p.position, devicePixelRatio))
        })
      : null
    const keys = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return // the editor or a menu has used it
      const mod = isMod(e), k = e.key.toLowerCase()
      // The web view's own reload would end every terminal, and its print shows the app instead of the note.
      if ((mod && (k === 'r' || k === 'p')) || e.key === 'F5') e.preventDefault()
      if (presenting || document.querySelector('dialog[open]')) {
        if (mod && k === 'k') { e.preventDefault(); palette = false }
        return
      }
      if (mod && k === 'k') { e.preventDefault(); palette = true }
      else if (mod && e.shiftKey && k === 'f') { e.preventDefault(); setMode('find') }
      else if (mod && k === 'n') { e.preventDefault(); create('note') }
      else if (mod && k === 'd') { e.preventDefault(); openDaily() }
      else if (mod && k === 'w') { e.preventDefault(); if (terminals?.closeEnded()) return; if (current) closeTab(current); else if (two) closeSide() }
      else if (e.ctrlKey && e.key === 'Tab') { e.preventDefault(); cycle(e.shiftKey ? -1 : 1) }
      else if (mod && k === 'e' && doc?.text && !drawing && !code) { e.preventDefault(); toggleMode('edit') }
      else if (mod && k === 'g') { e.preventDefault(); toggleMode('orbit') }
      else if (e.key === 'F5' && current) { e.preventDefault(); present() }
      else if (e.key === 'F6' && two && !(e.target as HTMLElement).closest?.('.xterm')) { e.preventDefault(); otherSide() }
      else if (e.key === 'Escape' && tight && over) { e.preventDefault(); togglePanel() }
    }
    window.addEventListener('keydown', keys)
    // A click without a pointer comes from a screen reader or the like.
    const pressed = (e: Event) => { if (e.type === 'keydown' ? !(e as KeyboardEvent).repeat : e.type === 'pointerdown' || !(e as MouseEvent).detail) press++ }
    const presses = ['pointerdown', 'keydown', 'click']
    for (const t of presses) window.addEventListener(t, pressed, true)
    // A web page takes the mouse when it passes over, also from who captured it, and a drag would never end.
    // So pages don't see the mouse from a press outside them until its release.
    const hold = (e: PointerEvent) => { if (e.type === 'pointerdown' || !e.buttons) document.documentElement.toggleAttribute('data-held', e.type === 'pointerdown') }
    const holds = ['pointerdown', 'pointermove', 'pointerup', 'pointercancel'] as const
    for (const t of holds) window.addEventListener(t, hold, true)
    const resized = () => (narrow = small.matches)
    // A click in a web page goes to its frame, so all that is seen of it here is where the keyboard went.
    // From one page straight into another not even that is told, so it is watched while a page has the keyboard.
    let frame: Element | null = null, watch = 0
    const intoFrame = () => {
      clearTimeout(watch)
      const at = document.activeElement
      if (at?.tagName !== 'IFRAME') { frame = null; return }
      if (at !== frame) { press++; frame = at; const s = sideAt(at); if (s) focusSide(s) }
      if (two) watch = window.setTimeout(intoFrame, 200)
    }
    window.addEventListener('blur', intoFrame)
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
      const { updated, failed, left } = (e as CustomEvent<api.Moved>).detail
      if (updated.length) notice = `Updated links in ${updated.length} ${updated.length === 1 ? 'note' : 'notes'}`
      const wrong = []
      if (failed.length) wrong.push(`Couldn't update the links in ${failed.join(', ')}`)
      if (left.length) wrong.push(`The card or old versions of ${left.length === 1 ? left[0] : `${left.length} files`} couldn't be moved too. Rename it back to have them again`)
      if (wrong.length) error = wrong.join('. ')
    }
    window.addEventListener('orbis:links', links)
    return () => { for (const t of presses) window.removeEventListener(t, pressed, true); for (const t of holds) window.removeEventListener(t, hold, true); small.removeEventListener('change', resized); window.removeEventListener('blur', intoFrame); clearTimeout(watch); off(); offClose(); offDrop?.then((f) => f()); window.removeEventListener('keydown', keys); window.removeEventListener('keydown', early, true); window.removeEventListener('mousedown', side, true); window.removeEventListener('mouseup', side, true); window.removeEventListener('orbis:links', links) }
  })

  const crumb = (d: api.Doc) => [...d.card.path.split('/').slice(0, -1), d.card.title].join(' / ')
</script>

<div class="app" class:focus={focusMode}>
  <Titlebar {tabs} {current} other={other?.path ?? null} {home} {cards} onbeside={toSide} ondrag={overPage}
    ondrop={(p) => { const to = half; half = null; if (p && to) beside(p, to === 'left') }} onhome={goHome} onselect={(p) => open(p)} onclose={closeTab}
    canBack={back >= 0} canForward={forward >= 0} onstep={go} />

  <Sidebar bind:this={sidebar} {cards} {folders} {changed} {current} {info} {theme} {look} onlook={(l) => (look = l)} memory={!!memoryMode}
    onopen={openFile} onnew={create} onnewfolder={createFolder} onnewfile={createFile} onimport={importFiles} onrename={rename} ontrash={remove}
    onreveal={reveal} onview={openView} ontoday={openDaily} onfromtemplate={openTemplate} onexportfile={(p, kind) => exportAs(kind, p)} onsize={resize} {blockExternal} onblock={() => (blockExternal = !blockExternal)} onpalette={() => (palette = true)} onfolder={openFolder} ontheme={(t) => (theme = t)}
    {pins} onpin={togglePin} onbeside={toSide} onmove={move} onrenamefolder={renameFolder} ontrashfolder={removeFolder} onduplicate={duplicate}
    {capture} {captureNote} oncapture={(c) => (capture = c)}
    onexport={exportZip} onimportzip={importZip} onmemory={() => setMode('memory')} onconnect={() => connect?.showModal()} onbring={() => bringIn?.show()} onpane={toggleMode} onterminal={toggleTerminal} />

  <main class="sheet">
    {#if error}<p class="bar error" role="alert"><span>{error}</span><button onclick={() => (error = '')}>Dismiss</button></p>{/if}
    {#if missing && missing.from === current}<p class="bar notice" role="status"><span>No file named “{missing.name}” yet.</span><button onclick={createMissing}>Create it</button><button onclick={() => (missing = null)}>Dismiss</button></p>{/if}
    {#if notice}<p class="bar notice" role="status"><span>{notice}</span><button onclick={() => (notice = '')}>Dismiss</button></p>{/if}

    {#if home && !two && !claude && asking()}<p class="bar notice"><span>Claude is waiting for your answer.</span><button onclick={toggleClaude}>Show it</button></p>{/if}

    <div class="row">
    <div class="area" bind:this={area}>
      <div class={['body', { tight, short: !terminalBeside }]} style:--panel-right={two && isLeft(now) ? `${(1 - share) * 100}%` : '0px'}
        style:flex={terminalBeside ? `${share} 1 0` : undefined}>
        {#snippet page(s: Side, d: api.Doc | null, me: boolean, left: boolean)}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class={['doc', { on: me, two }]} role={two ? 'group' : undefined} aria-label={two ? `${left ? 'Left' : 'Right'} side: ${reading(s.mode) ? (d?.card.title ?? 'Home') : PANES[s.mode as keyof typeof PANES]}${me ? ', active' : ''}` : undefined} data-side={s.id}
            style:order={two && !left ? 2 : 0} style:flex={two ? `${left ? share : 1 - share} 1 0` : undefined}
            onpointerdowncapture={() => focusSide(s)} onfocusin={() => focusSide(s)}>
            {#if two || s.path || !reading(s.mode)}
              <div class="tools">
                {#if !reading(s.mode)}
                  <span class="crumb" data-path="">{PANES[s.mode as keyof typeof PANES]}</span>
                  <button onclick={() => from(s, () => setMode('view'))}>{s.path ? 'Back to file' : 'Back to Home'}</button>
                {:else if d}
                  <span class="crumb" data-path={d.card.path} title={d.card.path}>{crumb(d)}</span>
                {:else}
                  <span class="crumb" data-path="">Home</span>
                {/if}
                <!-- The buttons are the active side's; the other one shows its name and can be closed. -->
                {#if me && doc && (reading(mode) || mode === 'orbit')}
                  {#if reading(mode) && doc.text && !drawing && !code}<button onclick={() => toggleMode('edit')} title="{modKey}+E">{mode === 'edit' ? 'Read' : 'Edit'}</button>{/if}
                  {#if mode === 'edit' && !two && !terminalBeside && /\.(md|markdown)$/i.test(doc.card.path)}<button aria-pressed={split} onclick={() => (split = !split)}>Side by side</button>{/if}
                  <button class="roomy" aria-pressed={mode === 'orbit'} onclick={() => toggleMode('orbit')} title="{modKey}+G">Connections</button>
                  {#if drawing || code}<button class="roomy" aria-pressed={focusMode} onclick={() => (focusMode = !focusMode)} title="{modKey} .">Focus</button>{/if}
                  <RunButton {doc} />
                  {#if canPresent}<button class="roomy" onclick={present} title="F5">Present</button>{/if}
                  <button class="panel" aria-pressed={panelShown} aria-label="Info panel" title="Info panel" onclick={togglePanel}><Icon name="panel" /></button>
                {/if}
                {#if me}<button class={['panel ask', { asking: asking() }]} aria-pressed={claude} aria-label={asking() ? 'Ask Claude, waiting for your answer' : 'Ask Claude'} title="Ask Claude" onclick={toggleClaude}><Icon name="chat" />{#if asking()}<span class="dot agent"></span>{/if}</button>{/if}
                {#if two}<button class="panel shut" aria-label="Close the {left ? 'left' : 'right'} side" title="Close this side" onclick={() => closeSide(s)}><Icon name="close" /></button>{/if}
              </div>
            {/if}

            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <div class="stage" tabindex="-1">
              {#if s.mode === 'find'}
                <Find {cards} onopen={(p, line) => from(s, () => openAt(p, line))} />
              {:else if s.mode === 'tags'}
                <Tags {cards} onopen={(p) => from(s, () => open(p, { m: 'view' }))} />
              {:else if s.mode === 'tasks'}
                <Tasks {cards} onopen={(p, line) => from(s, () => openAt(p, line))} />
              {:else if s.mode === 'git'}
                <Git onopen={(p) => from(s, () => open(p, { m: 'view' }))} saveTyped={async () => (await saveAll('Nothing was done')) && ((await cardPanel?.flush()) ?? true)} />
              {:else if s.mode === 'project'}
                <Project onerror={fail} />
              {:else if s.mode === 'memory'}
                <Memory mode={memoryMode} />
              {:else if s.mode === 'orbit'}
                <Graph focus={s.path} onopen={(p) => from(s, () => open(p, { m: 'view' }))} />
              {:else if d && isDrawing(d)}
                {#key d.card.path}
                  <Draw bind:this={editors[s.id]} doc={d} active={me} onsaved={saved} onerror={(e) => (error = e)} onchange={change(s)} />
                {/key}
              {:else if d && (isCodeDoc(d) || s.mode === 'edit')}
                {#key d.card.path}
                  <Editor bind:this={editors[s.id]} doc={d} onsaved={saved} onerror={(e) => (error = e)} onchange={change(s)} split={split && !two && !terminalBeside}
                    ondefinition={(...at) => s.id !== now.id || openDefinition(...at)}
                    links={{ open: (p) => from(s, () => open(p)), wiki: (name) => from(s, () => openWiki(name)), external: (u) => api.openExternal(u).catch(fail) }} />
                {/key}
              {:else if d && isView(d.card.path)}
                {#key d.card.path}<ViewPane doc={d} onopen={(p) => from(s, () => open(p, { m: 'view' }))} onerror={fail} />{/key}
              {:else if d}
                <Viewer doc={d} epoch={policy} shows={s.shows} onchange={change(s)} onopen={(p) => from(s, () => open(p, { m: 'view' }))} onwiki={(name) => from(s, () => openWiki(name))} onexternal={(u) => api.openExternal(u).catch(fail)} />
              {:else if !s.path}
                <Home {cards} {changes} onopen={(p, tab) => from(s, () => openFile(p, tab))} onnew={() => from(s, () => create('note'))} onfolder={() => openFolder(null)} onconnect={() => connect?.showModal()} onimport={() => from(s, importFiles)} onbring={() => bringIn?.show()} />
              {/if}
            </div>
          </div>
        {/snippet}
        {#each sides as s (s.id)}{@render page(s, s.doc, s.id === now.id, isLeft(s))}{/each}
        {#if two}<SplitEdge bind:share />{/if}

        {#if panelShown && doc && reading(mode) && !isView(doc.card.path)}
          <CardPanel bind:this={cardPanel} {doc} onopen={(p) => open(p, { m: 'view' })} onsave={saveCard} onprop={(key, value) => cardChange((path) => api.setProperty(path, key, value))} onleaveprop={saveProperty}
            onrestore={(id) => cardChange((path) => api.restore(path, id))} ondelete={remove} />
        {/if}
      </div>
      {#if terminalBeside}<SplitEdge bind:share />{/if}
      {#if aside && waiting}
        <section class="place" style:flex="{1 - share} 1 0" aria-label="Terminal">
          <button class="open" onclick={() => openTerminal()}><Icon name="terminal" />Open the terminal here</button>
          <button class="panel" aria-label="Close the right side" title="Close this side" onclick={() => (waiting = false)}><Icon name="close" /></button>
        </section>
      {/if}
      {#if shells && info}
        <Terminals bind:this={terminals} shown={terminalShown} setup={shells} scale={textScale} root={info.root} files={cards.map((c) => c.path)} {aside} {share}
          onhide={hideTerminal} onmove={() => moveTerminal()} onfile={openAt} onerror={fail} />
      {/if}
      {#if half}<div class={['half', half]}></div>{/if}
    </div>
    {#if claude}<AgentPanel folder={info?.name ?? ''} onopen={(p) => { aroundClaude(); open(p) }} onclose={hideClaude} />{/if}
    </div>
    <Update bind:this={update} before={beforeUpdate} />
  </main>
</div>

{#if palette}
  <Palette {cards} {commands} onopen={openFile} onclose={() => (palette = false)} />
{/if}

<!-- What Claude does is said even while its panel is hidden. -->
<span class="sr" role="status" data-claude>{chat.said}</span>

<Shortcuts bind:this={shortcuts} {capture} />

<Trust bind:this={trust} folder={info?.name ?? ''} root={info?.root ?? ''} onerror={fail} />

<BringIn bind:this={bringIn} onfolder={() => openFolder(null)} ondone={refresh} />

<dialog class="connect" bind:this={connect} aria-labelledby="connect-title" onclose={() => (copied = '')}>
  <header>
    <h2 id="connect-title">Connect an agent</h2>
    <button aria-label="Close" onclick={() => connect?.close()}><Icon name="close" /></button>
  </header>
  <p>The agent can then search and read this folder, and changes it makes through Orbis are marked so you can undo them. Files it edits directly aren’t marked.</p>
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
  <Slides {doc} onclose={() => { presenting = false; reloadAll() }} />
{/if}

{#if dropping}
  <div class="drop" role="status"><span><Icon name="upload" />Drop to add to this folder</span></div>
{/if}

<style>
  /* Rows and columns are pinned to the window: without that they grow to the content and nothing can scroll. */
  .app { --side: 248px; display: grid; grid-template-columns: var(--side) minmax(0, 1fr); grid-template-rows: 46px minmax(0, 1fr); height: 100vh; overflow: hidden; background: var(--chrome); }
  .sheet { display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--sheet); border: solid var(--line); border-width: 1px 0 0 1px; border-radius: 12px 0 0 0; overflow: hidden; }
  /* All that is open, and Claude beside it. */
  .row { position: relative; flex: 1; display: flex; min-width: 0; min-height: 0; }
  /* The page, with the terminal under it or beside it. */
  .area { position: relative; flex: 1; display: flex; min-height: 0; min-width: 0; }
  .area:has(> .short) { flex-direction: column; }
  .body { position: relative; flex: 1; display: flex; min-width: 0; min-height: 0; }
  .doc { flex: 1; display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .tools { display: flex; flex: none; align-items: center; gap: 4px; height: 48px; padding: 0 14px 0 22px; font-size: 15px; color: var(--ink-2); }
  .crumb { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tools button { flex: none; }
  .two, .place { min-width: min(220px, 50%); }
  .tight.body:not(.short) { min-width: min(220px, 50%); }
  /* With two sides, a line over the active one and a pale name on the other. */
  .two .tools { gap: 2px; padding: 0 6px 0 16px; border-top: 3px solid transparent; }
  .two.on .tools { border-top-color: var(--ink); }
  .two.on .crumb { color: var(--ink); font-weight: 600; }
  .two:not(.on) .crumb { color: var(--ink-3); }
  .stage:focus { outline: none; }
  :global([data-held] iframe) { pointer-events: none; }
  /* A narrow side keeps what has no key of its own; the rest is a key or the palette away. */
  .tools { container: tools / inline-size; position: relative; z-index: 4; } /* a menu opened from it lies over the page */
  @container tools (max-width: 400px) { .tools .roomy { display: none; } }
  @container tools (max-width: 300px) { .tools .ask:not(.asking) { display: none; } }
  .tight :global(> aside) { position: absolute; z-index: 15; top: 48px; right: var(--panel-right); bottom: 0; height: auto; max-width: 100%; background: var(--sheet); box-shadow: -10px 0 28px #17122b33; }
  .place { display: flex; align-items: flex-start; order: 2; padding: 8px 6px 8px 16px; background: var(--term); }
  .place .open { display: flex; align-items: center; gap: 8px; min-width: 0; margin: auto; border: 1.5px solid var(--line); }
  .place .panel { display: flex; flex: none; }
  .half { position: absolute; z-index: 20; inset: 0 50% 0 0; border: 2.5px dashed var(--agent); border-radius: 12px; background: color-mix(in srgb, var(--agent-soft) 70%, transparent); pointer-events: none; }
  .half.right { inset: 0 0 0 50%; }
  .panel { padding: 6px 8px; }
  .stage { flex: 1; min-height: 0; overflow: auto; position: relative; }
  .bar { display: flex; flex: none; align-items: center; gap: var(--s3); margin: 0; padding: 4px 14px 4px 22px; border-bottom: 1px solid var(--line); }
  .bar span { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .error { color: var(--danger); }
  .notice { background: var(--sheet-2); color: var(--ink-2); }

  .connect { width: min(640px, calc(100vw - 32px)); max-height: calc(100vh - 32px); overflow-y: auto; padding: 18px 22px 20px; border: 0; border-radius: 14px; background: var(--sheet); color: var(--ink); box-shadow: 0 18px 60px #17122b66; }
  .connect::backdrop { background: #17122b66; }
  .connect header { display: flex; align-items: center; }
  .connect h2 { flex: 1; margin: 0; font-size: 26px; font-weight: 700; }
  .connect header button { display: flex; padding: 6px; }
  .connect p { margin: 8px 0; color: var(--ink-2); }
  .connect button.other { border: 1px solid var(--line); }
  .connect .seen { margin: 14px 0 0; }
  .which { display: flex; flex-wrap: wrap; gap: 4px; }
  .which button { border: 1.5px solid var(--line); }
  .which button[aria-pressed="true"] { border-color: var(--agent); }
  pre { margin: 0 0 12px; max-height: 40vh; overflow: auto; padding: 12px; border-radius: 10px; background: var(--sheet-2); font: 13px/1.5 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; user-select: all; }

  .drop { position: fixed; inset: 0; z-index: 40; display: grid; place-items: center; padding: 20px; background: #17122b80; pointer-events: none; }
  .drop span { display: flex; align-items: center; gap: 10px; padding: 22px 30px; border: 2.5px dashed var(--agent); border-radius: 14px; background: var(--sheet); font-size: 20px; font-weight: 600; }

  /* Focus mode: the page and nothing else. */
  .app.focus { grid-template-columns: minmax(0, 1fr); }
  .app.focus :global(aside:not(.asking)), .app.focus .panel:not(.asking) { display: none; } /* a question from Claude stays */
  .sr { position: absolute; top: 0; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .app.focus .sheet { border-radius: 0; }

  @media (max-width: 900px) { .app { --side: 208px; } }
</style>
