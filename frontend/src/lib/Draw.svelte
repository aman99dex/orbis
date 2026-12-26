<!-- The canvas for .excalidraw files. It keeps Editor.svelte's contract (flush, sync,
     unsaved, conflicted), so App treats a drawing like any other open document. -->
<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import * as api from './api'
  import Changes from './Changes.svelte'
  import { isMod, onScale } from './platform'
  import { isDark, loadExcalidraw, onTheme, parseScene } from './scene'

  let { doc, active, onsaved, onerror, onchange }: {
    doc: api.Doc; active: boolean; onsaved: (path: string, content: string, revision: string) => void; onerror: (e: string) => void
    onchange: (write: () => Promise<unknown>) => Promise<unknown>
  } = $props()

  // Fixed for this component's lifetime: App keys it by path.
  const { card: { path }, content: initial, revision: opened } = untrack(() => doc)
  let revision = opened

  let host: HTMLDivElement
  let lib: typeof import('./excalidraw') | null = null
  let canvas: ReturnType<typeof import('./excalidraw').mount> | null = null
  let broken = $state(false)
  let conflict = $state(false)
  let status = $state<'saved' | 'unsaved' | 'saving'>('saved')
  let said = $state('') // result of an export
  let timer: ReturnType<typeof setTimeout>
  let told = '' // why the last save failed

  // Null until the person has touched something: until then nothing here can be a change,
  // so opening (or converting an agent's short form) never rewrites the file.
  let base: string | null = null
  let stamp = ''
  const dirty = () => {
    const s = canvas?.scene()
    return base !== null && !!s && lib!.signature(s) !== base
  }
  // Runs before Excalidraw sees the event, so `base` is the drawing as it was.
  function arm() {
    const s = base === null && canvas?.scene()
    if (s) { base = lib!.signature(s); stamp = canvas!.stamp() }
  }
  function changed() {
    if (base === null || !canvas || canvas.stamp() === stamp) return
    stamp = canvas.stamp()
    status = 'unsaved'
    said = ''
    clearTimeout(timer)
    if (!conflict) timer = setTimeout(() => enqueue(write), 700)
  }

  // One queue for everything that touches disk, so saves never overlap or race a reload.
  let queue: Promise<unknown> = Promise.resolve()
  function enqueue<T>(job: () => Promise<T>): Promise<T> {
    const next = queue.then(job)
    queue = next.catch(() => {})
    return next
  }

  async function write(): Promise<boolean> {
    if (conflict) return false
    if (!dirty()) { status = 'saved'; return true }
    const scene = canvas!.scene()!, sig = lib!.signature(scene), content = lib!.toJSON(scene)
    status = 'saving'
    try {
      revision = await api.saveContent(path, content, revision)
      base = sig
      told = ''
      status = dirty() ? 'unsaved' : 'saved'
      onsaved(path, content, revision)
      return true
    } catch (e) {
      status = 'unsaved'
      if (String(e).startsWith('CONFLICT')) {
        conflict = true
        if (String(e).includes('Another text saved')) onerror(String(e)) // it names the file that text is in
      }
      else {
        if (String(e) !== told) onerror((told = String(e))) // once, however often it is tried
        clearTimeout(timer)
        if (canvas) timer = setTimeout(() => enqueue(write), 5000) // the cause may pass
      }
      return false
    }
  }

  /** Saves until nothing is left unsaved. False: a conflict or an error stopped it. */
  export async function flush(): Promise<boolean> {
    clearTimeout(timer)
    told = '' // whoever asked is told again
    do { if (!(await enqueue(write))) return false } while (dirty())
    return true
  }
  export function unsaved() { return conflict || dirty() }
  export function conflicted() { return conflict }

  function close() {
    canvas?.unmount()
    canvas = null
    base = null
  }

  // Puts the file's text on the canvas, or shows that it can't be read.
  function show(content: string, undoable = false) {
    const raw = parseScene(content)
    try {
      if (!raw) throw new Error('not a drawing')
      if (canvas) canvas.load(raw, undoable)
      else {
        const mounted = lib!.mount(host.appendChild(Object.assign(document.createElement('div'), { className: 'excal' })), lib!.toScene(raw), {
          dark: isDark(), focus: active, onChange: changed,
          menu: [['Export PNG', () => exportAs('png')], ['Export SVG', () => exportAs('svg')], ['Copy as PNG', copyPNG]],
          onLink: (url) => { if (/^https?:/i.test(url)) api.openExternal(url).catch((e) => onerror(String(e))) },
        })
        canvas = { ...mounted, unmount: () => { mounted.unmount(); host.replaceChildren() } }
      }
      broken = false
      if (base !== null) { const s = canvas.scene()!; base = lib!.signature(s); stamp = canvas.stamp() }
    } catch (e) {
      console.warn(path, e)
      close()
      broken = true
    }
  }

  function adopt(d: api.Doc, undoable = false) {
    clearTimeout(timer)
    revision = d.revision
    conflict = false
    status = 'saved'
    show(d.content, undoable)
  }

  async function fromDisk() {
    const d = await api.openDoc(path)
    if (!d.text) throw `${path} can no longer be edited here`
    return d
  }

  /** The file may have changed outside. Returns the fresh copy once the canvas matches it. */
  export function sync(): Promise<api.Doc | null> {
    return enqueue(async () => {
      await ready
      const d = await fromDisk().catch((e) => { clearTimeout(timer); throw e })
      if (d.revision === revision) return conflict || dirty() ? null : d // our own save
      if (!dirty()) { adopt(d); return d }
      clearTimeout(timer)
      conflict = true
      status = 'unsaved'
      return null
    })
  }

  async function keepMine() {
    try {
      await enqueue(async () => { revision = (await api.openDoc(path)).revision; conflict = false })
      await flush()
    } catch (e) { onerror(String(e)) }
  }

  async function loadTheirs() {
    try {
      await enqueue(async () => {
        const d = await fromDisk()
        adopt(d, true)
        onsaved(path, d.content, d.revision)
      })
    } catch (e) { onerror(String(e)) }
  }

  // Exports go next to the drawing, under a name nothing else has: they never overwrite.
  async function exportAs(kind: 'png' | 'svg') {
    try {
      const s = canvas!.scene()!
      const blob = kind === 'png' ? await lib!.toPNG(s) : new Blob([await lib!.toSVG(s)], { type: 'image/svg+xml' })
      const to = await api.saveExport(path, kind, blob)
      said = `Saved ${to.split('/').pop()}`
    } catch (e) { onerror(String(e)) }
  }
  async function copyPNG() {
    try {
      // The clipboard takes the promise, so the click still counts while the picture is drawn.
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': lib!.toPNG(canvas!.scene()!) })])
      said = 'Copied as PNG'
    } catch (e) { onerror(String(e)) }
  }

  // The app's shortcuts keep working with the canvas focused; the rest belong to Excalidraw.
  function appKeys(node: HTMLElement) {
    const first = (e: KeyboardEvent) => {
      const k = e.key.toLowerCase()
      if (!((isMod(e) && !e.shiftKey && !e.altKey && ['k', 'n', 'w'].includes(k)) || (e.ctrlKey && e.key === 'Tab'))) {
        if (isMod(e) && k === 's') { e.preventDefault(); e.stopPropagation(); flush() }
        return
      }
      e.preventDefault(); e.stopPropagation()
      window.dispatchEvent(new KeyboardEvent('keydown', e))
    }
    // Ctrl+G is "group" here, even with nothing selected: it must not switch to Connections.
    const last = (e: KeyboardEvent) => { if (isMod(e) && e.key.toLowerCase() === 'g') { e.preventDefault(); e.stopPropagation() } }
    node.addEventListener('keydown', first, true)
    node.addEventListener('keydown', last)
    return { destroy() { node.removeEventListener('keydown', first, true); node.removeEventListener('keydown', last) } }
  }

  let started: () => void
  const ready = new Promise<void>((r) => (started = r))

  onMount(() => {
    let gone = false
    loadExcalidraw().then((m) => {
      if (gone) return
      lib = m
      show(initial)
      started()
    }).catch((e) => onerror(String(e)))
    const touched = ['pointerdown', 'keydown', 'paste', 'drop', 'click']
    for (const t of touched) window.addEventListener(t, arm, true)
    const off = onTheme(() => canvas?.theme(isDark())), offScale = onScale(() => canvas?.refresh())
    // App flushes before it switches away, so nothing is left to save here.
    return () => {
      gone = true
      clearTimeout(timer)
      off(); offScale()
      for (const t of touched) window.removeEventListener(t, arm, true)
      close()
    }
  })
</script>

<div class="wrap">
  <Changes {doc} {onchange} />
  {#if conflict}
    <div class="conflict" role="alert">
      <span>This file changed on disk while you had unsaved edits.</span>
      <button onclick={keepMine}>Keep mine</button>
      <button onclick={loadTheirs}>Load theirs</button>
    </div>
  {/if}
  {#if broken}
    <div class="broken" role="alert">
      <h2>This drawing can't be read</h2>
      <p>The file isn't a valid Excalidraw drawing. Orbis leaves it exactly as it is.</p>
      <p class="path">{path}</p>
    </div>
  {/if}
  <div class="host" hidden={broken} use:appKeys bind:this={host}></div>
  {#if !broken}<div class="status" aria-live="polite">{said || (status === 'saved' ? 'Saved' : status === 'saving' ? 'Saving…' : 'Unsaved')}</div>{/if}
</div>

<style>
  .wrap { position: absolute; inset: 0; display: flex; flex-direction: column; }
  /* isolation keeps Excalidraw's own z-indexes from climbing over the app's menus */
  .host { flex: 1; min-height: 0; position: relative; isolation: isolate; }
  /* `auto` gives Excalidraw its own thin scrollbars back; the app's wide ones cover its tools */
  .host :global(.excal) { position: absolute; inset: 0; scrollbar-color: auto; }
  /* wide enough for its own colour row, which else scrolls sideways */
  .host :global(.excalidraw .App-menu__left) { width: 13.5rem; overflow-x: hidden; }
  .host :global(.excalidraw) { --color-primary: var(--agent); }
  /* links to their website, and the button that leads there */
  .host :global(.help-icon), .host :global(.HelpDialog__header), .host :global(.library-menu-browse-button) { display: none !important; }
  .status { position: absolute; right: 16px; bottom: 18px; max-width: 40%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 13.5px; color: var(--ink-2); background: var(--sheet); padding: 1px 8px; border-radius: 99px; pointer-events: none; }
  .wrap:has(:global(.excalidraw--mobile)) .status { bottom: 72px; } /* a small window has its tools down there */
  .conflict { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 8px 16px; background: var(--sheet-2); border-bottom: 1px solid var(--line); font-weight: 600; }
  .conflict span { flex: 1; min-width: 20ch; }
  .conflict button { border: 1.5px solid var(--line); background: var(--sheet); }
  .broken { flex: 1; overflow: auto; display: flex; flex-direction: column; justify-content: center; align-items: center; gap: 8px; padding: 24px; text-align: center; }
  .broken h2 { margin: 0; font-size: 24px; font-weight: 700; }
  .broken p { margin: 0; color: var(--ink-2); }
  .broken .path { font: 13px var(--mono); overflow-wrap: anywhere; max-width: 100%; }
</style>
