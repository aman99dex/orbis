<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { EditorView, basicSetup } from 'codemirror'
  import { highlightSpecialChars, keymap } from '@codemirror/view'
  import { Annotation, Compartment, EditorSelection, Prec, Transaction, type Text } from '@codemirror/state'
  import { markdown, markdownLanguage } from '@codemirror/lang-markdown'
  import { languages } from '@codemirror/language-data'
  import { indentWithTab } from '@codemirror/commands'
  import { html as htmlLanguage } from '@codemirror/lang-html'
  import { completionStatus } from '@codemirror/autocomplete'
  import { HighlightStyle, syntaxHighlighting } from '@codemirror/language'
  import { tags as t } from '@lezer/highlight'

  // Token colours from the app palette so both themes stay readable.
  const orbisHighlight = HighlightStyle.define([
    { tag: t.heading, fontWeight: '700', color: 'var(--ink)', fontFamily: 'var(--ui)', fontSize: '1.15em' },
    { tag: [t.strong], fontWeight: '600' },
    { tag: [t.emphasis], fontStyle: 'italic' },
    { tag: [t.link, t.url], color: 'var(--agent)' },
    { tag: [t.processingInstruction, t.meta, t.contentSeparator, t.punctuation, t.angleBracket], color: 'var(--ink-2)' },
    { tag: [t.monospace], fontFamily: 'var(--mono)' },
    { tag: [t.quote], color: 'var(--ink-2)', fontStyle: 'italic' },
    { tag: [t.list], color: 'var(--ink-2)' },
    // code blocks inside a note
    { tag: [t.keyword, t.operatorKeyword, t.modifier, t.self], color: 'var(--code-word)', fontWeight: '600' },
    { tag: [t.string, t.regexp, t.attributeValue], color: 'var(--code-text)' },
    { tag: [t.number, t.bool, t.null, t.atom], color: 'var(--code-value)' },
    { tag: [t.function(t.variableName), t.function(t.propertyName), t.macroName], color: 'var(--code-call)' },
    { tag: [t.typeName, t.className, t.namespace, t.tagName], color: 'var(--code-type)' },
    { tag: [t.propertyName, t.attributeName], color: 'var(--code-name)' },
    { tag: [t.comment], color: 'var(--ink-3)', fontStyle: 'italic' },
  ])
  import * as api from './api'
  import { codeColours, indentOf, isCode, language, languageName } from './code'
  import { noteView, startOfText } from './noteView'
  import Changes from './Changes.svelte'
  import Outline from './Outline.svelte'
  import { live, orbisSyntax } from './live'
  import { drawnBlocks } from './blocks'
  import { completions } from './complete'
  import { alignOnLeave, nextCell, nextRow, prevCell } from './tables'
  import { inserting, linkImages } from './insert'
  import { follow, type Follow } from './follow'
  import { fixRefs, headings, render, stripFrontmatter, type Heading } from './md'
  import { bodyOffset, keepEndings } from './changes'
  import type { State as HelpState, codeHelp as helpFor } from './lsp'

  let { doc, onsaved, onerror, onchange, links, split = false, ondefinition }: {
    doc: api.Doc; onsaved: (path: string, content: string, revision: string) => void; onerror: (e: string) => void
    onchange?: (write: () => Promise<unknown>) => Promise<unknown>
    links: Follow; split?: boolean; ondefinition?: (path: string, line: number, column: number) => boolean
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
  let told = '' // why the last save failed
  let view: EditorView

  // Fixed for this editor's lifetime: App keys it by path, and `doc` moves on before it is destroyed.
  const { card: { path }, content: initial, revision: opened } = untrack(() => doc)
  let base = initial // the text on disk: CodeMirror works in \n, and each line is written back with its own ending
  let revision = opened
  let saved: Text // what is on disk at `revision`
  const dirty = () => !view.state.doc.eq(saved)
  const contents = (t: Text) => keepEndings(base, t.toString())
  const toText = (s: string) => view.state.toText(s)
  const outsideChange = Annotation.define<boolean>()

  const isNote = /\.(md|markdown)$/i.test(path)
  const code = isCode(path)
  let place = $state('') // line and column, in code
  let help: ReturnType<typeof helpFor> = null // a language server's, once asked for
  let helping = $state.raw<{ state: HelpState; server: string } | null>(null)
  let counts = $state.raw({ words: 0, chars: 0, picked: false })
  let counting: ReturnType<typeof setTimeout>
  let outline = $state.raw<Heading[]>([])
  let preview = $state<HTMLElement>()
  let html = $state('')
  let later: ReturnType<typeof setTimeout>

  // Words and characters of the text below the frontmatter, or of what is selected in it.
  function count(text = view.state.doc.toString(), body = stripFrontmatter(text)) {
    const front = text.length - body.length, ranges = view.state.selection.ranges.filter((r) => !r.empty)
    const part = ranges.length ? ranges.map((r) => text.slice(Math.max(r.from, front), Math.max(r.to, front))).join('\n') : body
    counts = {
      words: part.match(/[\p{L}\p{N}]+(?:['’_-][\p{L}\p{N}]+)*/gu)?.length ?? 0,
      chars: part.length - (part.match(/[\n\uDC00-\uDFFF]/g)?.length ?? 0), // line breaks don't count, an emoji counts once
      picked: ranges.length > 0,
    }
  }
  const many = (n: number, what: string) => `${n.toLocaleString('en-US')} ${what}${n === 1 ? '' : 's'}`

  // Outline, word count and preview are worked out after typing pauses, not on each key.
  function summarise() {
    if (!view || code) return
    const text = view.state.doc.toString(), body = stripFrontmatter(text)
    count(text, body)
    if (!isNote) return
    outline = headings(body)
    html = split ? render(body, true) : ''
  }
  $effect(() => { void split; untrack(summarise) })
  $effect(() => {
    if (!preview || !html) return
    fixRefs(preview, path)
    untrack(follower)
  })

  const offset = () => bodyOffset(view.state.doc.toString())
  function jump(h: Heading) {
    const at = view.state.doc.line(Math.min(view.state.doc.lines, offset() + h.line + 1))
    view.dispatch({ selection: { anchor: at.to }, effects: EditorView.scrollIntoView(at.from, { y: 'start', yMargin: 8 }) })
    view.focus()
  }

  // The preview follows the line at the top of the editor.
  function follower() {
    if (!preview) return
    const s = view.scrollDOM, pane = preview.parentElement!
    if (s.scrollTop + s.clientHeight >= s.scrollHeight - 2) { pane.scrollTop = pane.scrollHeight; return }
    const block = view.lineBlockAtHeight(s.getBoundingClientRect().top - view.documentTop)
    const line = view.state.doc.lineAt(block.from).number - 1 - offset()
    let before: HTMLElement | null = null, after: HTMLElement | null = null
    for (const el of preview.querySelectorAll<HTMLElement>('[data-src]')) {
      if (Number(el.dataset.src) <= line) before = el
      else { after = el; break }
    }
    if (!before || s.scrollTop < 4) { pane.scrollTop = 0; return }
    const y = (el: HTMLElement) => el.getBoundingClientRect().top - pane.getBoundingClientRect().top + pane.scrollTop
    const a = Number(before.dataset.src), b = after ? Number(after.dataset.src) : a
    pane.scrollTop = y(before) + (after && b > a ? (y(after) - y(before)) * ((line - a) / (b - a)) : 0)
  }

  function previewClick(e: MouseEvent) {
    const a = (e.target as HTMLElement).closest('a')
    if ((e.target as HTMLElement).closest('input')) e.preventDefault() // tick boxes on the left
    if (!a) return
    e.preventDefault()
    const href = a.getAttribute('href') || ''
    if (href.startsWith('#')) preview!.querySelector(`[id="h-${CSS.escape(href.slice(1))}"]`)?.scrollIntoView({ block: 'start' })
    else follow(path, href, links)
  }

  /** Puts the cursor on a line of the file (0-based), at its end or a column, and scrolls to it. */
  export function goto(line: number, column = Infinity) {
    const at = view.state.doc.line(Math.min(view.state.doc.lines, line + 1))
    view.dispatch({ selection: { anchor: Math.min(at.to, at.from + column) }, effects: EditorView.scrollIntoView(at.from, { y: 'center' }) })
    view.focus()
  }

  /** For the command palette: null where there is no code help. */
  export const codeHelp = () => helping && { on: helping.state !== 'off', toggle: () => help?.toggle() }

  /** Links images that are now in the folder at the cursor. */
  export function addImages(paths: string[]) { linkImages(view, path, paths) }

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
      base = content
      told = ''
      status = dirty() ? 'unsaved' : 'saved'
      onsaved(path, content, revision)
      help?.saved()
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
        if (view.dom.isConnected) timer = setTimeout(() => enqueue(write), 5000) // the cause may pass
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
    base = d.content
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
    const colours = new Compartment()
    const where = () => {
      const at = view.state.selection.main.head, line = view.state.doc.lineAt(at)
      place = `Line ${line.number}, column ${at - line.from + 1}`
    }
    view = new EditorView({
      parent: host,
      doc: initial,
      extensions: [
        // Above basicSetup's own Mod-i and Shift-Mod-k.
        md ? Prec.high(keymap.of([
          { key: 'Mod-b', run: wrap('**'), stopPropagation: true }, { key: 'Mod-i', run: wrap('*'), stopPropagation: true }, { key: 'Shift-Mod-k', run: link, stopPropagation: true },
        ])) : [],
        // Tab and Enter belong to tables only inside one; completion keeps them while it is open.
        md ? Prec.high(keymap.of([
          { key: 'Tab', run: (v) => completionStatus(v.state) !== 'active' && nextCell(v), shift: prevCell },
          { key: 'Enter', run: (v) => completionStatus(v.state) !== 'active' && nextRow(v) },
        ])) : [],
        basicSetup,
        // Ones basicSetup leaves unseen that turn or hide text, and so code that can run.
        highlightSpecialChars({ addSpecialChars: /[\u202a-\u202c\u2060-\u2065\u2068]/g }),
        syntaxHighlighting(isNote ? orbisHighlight : codeColours),
        code ? [colours.of([]), indentOf(initial), keymap.of([indentWithTab])] : EditorView.lineWrapping,
        // The system's spell checker, for writing only; CodeMirror turns it off by default.
        /\.(md|markdown|txt)$/.test(p) ? EditorView.contentAttributes.of({ spellcheck: 'true', autocorrect: 'off', autocapitalize: 'off' }) : [],
        // markdown() is also what makes Enter continue lists and task lists.
        md ? [
          markdown({ base: markdownLanguage, codeLanguages: languages, extensions: orbisSyntax }),
          noteView, live(path, links), drawnBlocks(path), completions, alignOnLeave, inserting(path, onerror),
        ] : /\.(html?|svg)$/.test(p) ? htmlLanguage() : [],
        EditorView.domEventObservers({ scroll: () => follower() }),
        keymap.of([{ key: 'Mod-s', run: () => { flush().then((ok) => { if (ok) help?.check() }); return true } }]),
        EditorView.updateListener.of((u) => {
          if (code) { if (u.docChanged || u.selectionSet) where() } else
          if (u.docChanged) { clearTimeout(later); later = setTimeout(summarise, 300) }
          else if (u.selectionSet && (counts.picked || !u.state.selection.main.empty)) { clearTimeout(counting); counting = setTimeout(count, 200) }
          if (!u.docChanged || u.transactions.some((tr) => tr.annotation(outsideChange))) return
          status = 'unsaved'
          clearTimeout(timer)
          if (!conflict) timer = setTimeout(() => enqueue(write), 700) // autosave after a short pause
        }),
        EditorView.theme({
          '&': { height: '100%', background: 'var(--sheet)', color: 'var(--ink)' },
          '.cm-scroller': { fontFamily: /\.(md|markdown|txt)$/.test(p) ? 'var(--read)' : 'var(--mono)', fontSize: /\.(md|markdown|txt)$/.test(p) ? 'calc(16.5px * var(--text-scale, 1))' : 'calc(14px * var(--text-scale, 1))', lineHeight: code ? '1.55' : '1.65' },
          '.cm-content': { ...(code ? {} : { maxWidth: '760px', margin: '0 auto' }), padding: '14px 8px 120px', caretColor: 'var(--agent)' },
          '.cm-gutters': { background: 'var(--sheet)', border: 'none', color: 'var(--ink-3)', fontFamily: 'var(--ui)', fontSize: '13px' },
          '.cm-activeLine, .cm-activeLineGutter': { background: 'color-mix(in srgb, var(--sheet-2) 60%, transparent)' },
          '&.cm-focused': { outline: 'none' },
          '.cm-cursor': { borderLeftColor: 'var(--agent)', borderLeftWidth: '2px' },
          '.cm-selectionBackground, &.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, ::selection': { background: 'var(--agent-soft) !important' },
          '.cm-tooltip': { background: 'var(--sheet)', color: 'var(--ink)', border: '1px solid var(--line)', borderRadius: '10px', overflow: 'hidden', boxShadow: '0 8px 24px rgb(0 0 0 / .18)' },
          '.cm-tooltip.cm-tooltip-autocomplete > ul': { fontFamily: 'var(--ui)', fontSize: '14.5px', maxHeight: '16em', padding: '4px' },
          '.cm-tooltip.cm-tooltip-autocomplete > ul > li': { padding: '4px 10px', borderRadius: '6px' },
          '.cm-tooltip.cm-tooltip-autocomplete > ul > li[aria-selected]': { background: 'var(--agent-soft)', color: 'var(--ink)' },
          '.cm-completionDetail': { color: 'var(--ink-3)', fontStyle: 'normal', fontSize: '12.5px' },
          '.cm-panels': { background: 'var(--sheet-2)', color: 'var(--ink)', fontFamily: 'var(--ui)' },
        }),
      ],
    })
    saved = view.state.doc
    if (code) {
      where()
      language(path).then((l) => { if (view.dom.isConnected) view.dispatch({ effects: colours.reconfigure(l) }) }).catch((e) => console.warn(path, e))
      import('./lsp').then((lsp) => {
        if (view.dom.isConnected) help = lsp.codeHelp(view, path, { onstate: (state, server) => (helping = { state, server }), onerror, open: (p, line, column) => !!ondefinition?.(p, line, column) })
      })
    }
    if (md) view.dispatch({ selection: { anchor: startOfText(view.state) } })
    view.focus()
    summarise()
    // App flushes before it switches away, so nothing is left to save here.
    return () => { clearTimeout(timer); clearTimeout(later); clearTimeout(counting); help?.close(); view.destroy() }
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
  <div class={['panes', { split: split && isNote }]}>
    <div class="host" bind:this={host}></div>
    {#if split && isNote}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <section class="preview" aria-label="Preview" onclick={previewClick}>
        <div class="prose" bind:this={preview}>{@html html}</div>
      </section>
    {/if}
    <Outline items={outline} onjump={jump} />
  </div>
  <div class="status">{#if code}<span class="words">{languageName(path)}</span><span class="more">{place}</span>{#if helping}<button class="help" aria-pressed={helping.state === 'on'} onclick={() => help?.toggle()}
      title={helping.state === 'on' ? `From ${helping.server}. Press to turn it off.` : helping.state === 'off' ? 'Suggests names and underlines mistakes as you type. Uses a free helper program on this computer.' : 'Press to stop'}>{helping.state === 'on' ? 'Code help: on' : helping.state === 'off' ? 'Turn on code help' : 'Starting code help…'}</button><span class="sr" role="status">Code help is {helping.state}</span>{/if}{:else}<span class="words">{many(counts.words, 'word')}</span><span class="more">{many(counts.chars, 'character')}{counts.picked ? ' selected' : counts.words ? ` · ${Math.ceil(counts.words / 230)} min read` : ''}</span>{/if}<span aria-live="polite">{status === 'saved' ? 'Saved' : status === 'saving' ? 'Saving…' : 'Unsaved'}</span></div>
</div>

<style>
  .wrap { position: absolute; inset: 0; display: flex; flex-direction: column; }
  .panes { flex: 1; min-height: 0; display: grid; grid-template: minmax(0, 1fr) / minmax(0, 1fr); position: relative; }
  .panes.split { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
  .host { min-height: 0; }
  .preview { overflow: auto; border-left: 1px solid var(--line); position: relative; }
  .words, .more, .help { margin-right: 10px; }
  .help { padding: 0 4px; border-radius: 6px; font-weight: inherit; text-decoration: underline; text-decoration-color: var(--line); text-underline-offset: 3px; }
  @media (max-width: 900px) { .more { display: none; } }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .conflict { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 8px 16px; background: var(--sheet-2); border-bottom: 1px solid var(--line); font-weight: 600; }
  .conflict span { flex: 1; min-width: 20ch; }
  .conflict button { border: 1.5px solid var(--line); background: var(--sheet); }
  .status { position: absolute; right: 16px; bottom: 10px; font-size: 13.5px; color: var(--ink-2); background: var(--sheet); padding: 1px 8px; border-radius: 99px; }
</style>
