<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { EditorView, basicSetup } from 'codemirror'
  import { keymap } from '@codemirror/view'
  import { Annotation, EditorSelection, Prec, Transaction, type Text } from '@codemirror/state'
  import { markdown } from '@codemirror/lang-markdown'
  import { html } from '@codemirror/lang-html'
  import { HighlightStyle, syntaxHighlighting } from '@codemirror/language'
  import { tags as t } from '@lezer/highlight'

  // Token colours from the app palette so both themes stay readable.
  const orbisHighlight = HighlightStyle.define([
    { tag: t.heading, fontWeight: '800', color: 'var(--ink)', fontFamily: 'var(--ui)', fontSize: '1.15em' },
    { tag: [t.strong], fontWeight: '700' },
    { tag: [t.emphasis], fontStyle: 'italic' },
    { tag: [t.link, t.url], color: 'var(--agent)' },
    { tag: [t.processingInstruction, t.meta, t.contentSeparator, t.punctuation, t.angleBracket], color: 'var(--ink-2)' },
    { tag: [t.monospace], fontFamily: 'var(--mono)' },
    { tag: [t.quote], color: 'var(--ink-2)', fontStyle: 'italic' },
    { tag: [t.tagName, t.keyword], color: 'var(--agent)', fontWeight: '700' },
    { tag: [t.attributeName, t.list], color: 'var(--ink-2)' },
    { tag: [t.attributeValue, t.string], color: 'var(--agent)' },
    { tag: [t.comment], color: 'var(--ink-2)', fontStyle: 'italic' },
  ])
  import * as api from './api'
  import { noteView, startOfText } from './noteView'
  import Changes from './Changes.svelte'

  let { doc, onsaved, onerror, onchange }: {
    doc: api.Doc; onsaved: (path: string, content: string, revision: string) => void; onerror: (e: string) => void
    onchange?: (write: () => Promise<unknown>) => Promise<unknown>
  } = $props()

  // Keep and Undo rewrite the file: typed text goes to disk first, then the editor catches up.
  const change = async (write: () => Promise<unknown>) => {
    if (onchange) return onchange(write)
    if (!(await flush())) return
    await write()
    await sync()
  }

  let host: HTMLDivElement
  let status = $state<'saved' | 'unsaved' | 'saving'>('saved')
  let conflict = $state(false)
  let timer: ReturnType<typeof setTimeout>
  let view: EditorView

  // Fixed for this editor's lifetime: App keys it by path, and `doc` moves on before it is destroyed.
  const { card: { path }, content: initial, revision: opened } = untrack(() => doc)
  const crlf = initial.includes('\r\n') // CodeMirror works in \n; write the file's own endings back
  let revision = opened
  let saved: Text // what is on disk at `revision`
  const dirty = () => !view.state.doc.eq(saved)
  const contents = (t: Text) => (crlf ? t.toString().replace(/\n/g, '\r\n') : t.toString())
  const toText = (s: string) => view.state.toText(s)
  const outsideChange = Annotation.define<boolean>()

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
    const snap = view.state.doc
    status = 'saving'
    try {
      const content = contents(snap)
      revision = await api.saveContent(path, content, revision)
      saved = snap
      status = dirty() ? 'unsaved' : 'saved'
      onsaved(path, content, revision)
      return true
    } catch (e) {
      status = 'unsaved'
      if (String(e).startsWith('CONFLICT')) conflict = true
      else onerror(String(e))
      return false
    }
  }

  /** Saves until nothing is left unsaved. False: a conflict or an error stopped it. */
  export async function flush(): Promise<boolean> {
    clearTimeout(timer)
    do { if (!(await enqueue(write))) return false } while (dirty())
    return true
  }

  export function unsaved() { return conflict || dirty() }
  export function conflicted() { return conflict }

  // Change only what differs, so the cursor and scroll position stay put.
  function replace(next: Text, undoable: boolean) {
    const a = view.state.doc.toString(), b = next.toString()
    let from = 0, end = 0
    while (from < a.length && a[from] === b[from]) from++
    while (end < a.length - from && end < b.length - from && a[a.length - 1 - end] === b[b.length - 1 - end]) end++
    view.dispatch({
      changes: { from, to: a.length - end, insert: toText(b.slice(from, b.length - end)) },
      annotations: [outsideChange.of(true), Transaction.addToHistory.of(undoable)],
    })
  }

  function adopt(d: api.Doc, undoable = false) {
    clearTimeout(timer)
    revision = d.revision
    saved = toText(d.content)
    if (dirty()) replace(saved, undoable)
    conflict = false
    status = 'saved'
  }

  // A file that grew too big to edit comes back empty; never adopt that over the text.
  async function fromDisk() {
    const d = await api.openDoc(path)
    if (!d.text) throw `${path} can no longer be edited here`
    return d
  }

  /** The file may have changed outside. Returns the fresh copy once the editor matches it. */
  export function sync(): Promise<api.Doc | null> {
    return enqueue(async () => {
      const d = await fromDisk().catch((e) => { clearTimeout(timer); throw e }) // gone: don't autosave into the void
      if (d.revision === revision) return conflict || dirty() ? null : d // our own save
      if (!dirty() || view.state.doc.eq(toText(d.content))) { adopt(d); return d }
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
        adopt(d, true) // undoable: Ctrl+Z brings your text back
        onsaved(path, d.content, d.revision)
      })
    } catch (e) { onerror(String(e)) }
  }

  // Wrap the selection in `mark`, or take it off again.
  function wrap(mark: string) {
    return (v: EditorView) => {
      const n = mark.length
      v.dispatch(v.state.changeByRange(({ from, to }) => {
        const doc = v.state.doc
        const has = doc.sliceString(from - n, from) === mark && doc.sliceString(to, to + n) === mark
        return {
          changes: has ? [{ from: from - n, to: from }, { from: to, to: to + n }] : [{ from, insert: mark }, { from: to, insert: mark }],
          range: EditorSelection.range(from + (has ? -n : n), to + (has ? -n : n)),
        }
      }), { userEvent: 'input' })
      return true
    }
  }

  // Selection becomes the link text, with the cursor where the address goes.
  function link(v: EditorView) {
    v.dispatch(v.state.changeByRange(({ from, to }) => ({
      changes: [{ from, insert: '[' }, { from: to, insert: ']()' }],
      range: EditorSelection.cursor(from === to ? from + 1 : to + 3),
    })), { userEvent: 'input' })
    return true
  }

  onMount(() => {
    const p = path.toLowerCase()
    const md = /\.(md|markdown)$/.test(p)
    view = new EditorView({
      parent: host,
      doc: initial,
      extensions: [
        // Above basicSetup's own Mod-i and Shift-Mod-k.
        md ? Prec.high(keymap.of([
          { key: 'Mod-b', run: wrap('**'), stopPropagation: true }, { key: 'Mod-i', run: wrap('*'), stopPropagation: true }, { key: 'Shift-Mod-k', run: link, stopPropagation: true },
        ])) : [],
        basicSetup,
        syntaxHighlighting(orbisHighlight),
        EditorView.lineWrapping,
        // markdown() is also what makes Enter continue lists and task lists.
        md ? [markdown(), noteView] : /\.(html?|svg)$/.test(p) ? html() : [],
        keymap.of([{ key: 'Mod-s', run: () => { flush(); return true } }]),
        EditorView.updateListener.of((u) => {
          if (!u.docChanged || u.transactions.some((tr) => tr.annotation(outsideChange))) return
          status = 'unsaved'
          clearTimeout(timer)
          if (!conflict) timer = setTimeout(() => enqueue(write), 700) // autosave after a short pause
        }),
        EditorView.theme({
          '&': { height: '100%', background: 'var(--sheet)', color: 'var(--ink)' },
          '.cm-scroller': { fontFamily: /\.(md|markdown|txt)$/.test(p) ? 'var(--read)' : 'var(--mono)', fontSize: /\.(md|markdown|txt)$/.test(p) ? '16.5px' : '14px', lineHeight: '1.65' },
          '.cm-content': { maxWidth: '760px', margin: '0 auto', padding: '14px 8px 120px', caretColor: 'var(--agent)' },
          '.cm-gutters': { background: 'var(--sheet)', border: 'none', color: 'var(--ink-3)', fontFamily: 'var(--ui)', fontSize: '13px' },
          '.cm-activeLine, .cm-activeLineGutter': { background: 'color-mix(in srgb, var(--sheet-2) 60%, transparent)' },
          '&.cm-focused': { outline: 'none' },
          '.cm-cursor': { borderLeftColor: 'var(--agent)', borderLeftWidth: '2px' },
          '.cm-selectionBackground, &.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, ::selection': { background: 'var(--agent-soft) !important' },
          '.cm-panels': { background: 'var(--sheet-2)', color: 'var(--ink)', fontFamily: 'var(--ui)' },
        }),
      ],
    })
    saved = view.state.doc
    if (md) view.dispatch({ selection: { anchor: startOfText(view.state) } })
    view.focus()
    // App flushes before it switches away, so nothing is left to save here.
    return () => { clearTimeout(timer); view.destroy() }
  })
</script>

<div class="wrap">
  <Changes {doc} onchange={change} />
  {#if conflict}
    <div class="conflict" role="alert">
      <span>This file changed on disk while you had unsaved edits.</span>
      <button onclick={keepMine}>Keep mine</button>
      <button onclick={loadTheirs}>Load theirs</button>
    </div>
  {/if}
  <div class="host" bind:this={host}></div>
  <span class="status" aria-live="polite">{status === 'saved' ? 'Saved' : status === 'saving' ? 'Saving…' : 'Unsaved'}</span>
</div>

<style>
  .wrap { position: absolute; inset: 0; display: flex; flex-direction: column; }
  .host { flex: 1; min-height: 0; }
  .conflict { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 8px 16px; background: var(--sheet-2); border-bottom: 1px solid var(--line); font-weight: 600; }
  .conflict span { flex: 1; min-width: 20ch; }
  .conflict button { border: 1.5px solid var(--line); background: var(--sheet); }
  .status { position: absolute; right: 16px; bottom: 10px; font-size: 13.5px; color: var(--ink-2); background: var(--sheet); padding: 1px 8px; border-radius: 99px; }
</style>
