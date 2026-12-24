// Live preview: Markdown looks formatted while it is edited, and the markup shows only
// where the cursor is. Decorations over the visible lines; the text is never changed,
// except when a person clicks a checkbox.
import { foldable, foldedRanges, foldEffect, syntaxTree, unfoldEffect } from '@codemirror/language'
import type { MarkdownConfig } from '@lezer/markdown'
import { tags } from '@lezer/highlight'
import { EditorState, type Range, type StateEffect } from '@codemirror/state'
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from '@codemirror/view'
import { cards, vaultURL } from './api'
import { findFile, frontmatterLength, resolvePath } from './changes'
import { follow, type Follow } from './follow'
import { blockButtons, type BlockButtons } from './run.svelte'
import { blockEnding, fences, keepOutput, type Fence } from './runPlan'

const mark = { resolve: 'Highlight', mark: 'HighlightMark' }

/** `[[wikilinks]]`, `![[embeds]]` and `==highlights==` for the editor's parser. */
export const orbisSyntax: MarkdownConfig = {
  defineNodes: ['Wikilink', 'WikiMark', { name: 'Highlight', style: { 'Highlight/...': tags.content } }, 'HighlightMark'],
  parseInline: [{
    name: 'Wikilink', before: 'Link',
    parse(cx, next, pos) {
      if (next !== 91 && next !== 33) return -1
      const m = /^(!?\[\[)([^[\]\n]+)\]\]/.exec(cx.slice(pos, cx.end))
      if (!m) return -1
      const bar = m[2].indexOf('|'), open = pos + m[1].length, end = pos + m[0].length
      // With a label, the target hides along with the brackets.
      return cx.addElement(cx.elt('Wikilink', pos, end, [cx.elt('WikiMark', pos, bar < 0 ? open : open + bar + 1), cx.elt('WikiMark', end - 2, end)]))
    },
  }, {
    name: 'Highlight',
    parse(cx, next, pos) {
      if (next !== 61 || cx.char(pos + 1) !== 61 || cx.char(pos + 2) === 61) return -1
      return cx.addDelimiter(mark, pos, pos + 2, !/^\s|^$/.test(cx.slice(pos + 2, pos + 3)), !/^\s|^$/.test(cx.slice(pos - 1, pos)))
    },
  }],
}

class Checkbox extends WidgetType {
  constructor(readonly on: boolean) { super() }
  eq(o: Checkbox) { return o.on === this.on }
  ignoreEvent() { return true }
  // Kept in place when ticked, so the keyboard stays on it.
  updateDOM(box: HTMLElement) { (box as HTMLInputElement).checked = this.on; return true }
  toDOM(view: EditorView) {
    const box = document.createElement('input')
    box.type = 'checkbox'
    box.className = 'cm-task'
    box.checked = this.on
    box.setAttribute('aria-label', 'Done')
    box.addEventListener('mousedown', (e) => e.preventDefault()) // the editor keeps focus, so undo works
    box.addEventListener('change', () => {
      const at = view.posAtDOM(box)
      if (/^\[[ xX]\]$/.test(view.state.sliceDoc(at, at + 3))) view.dispatch({ changes: { from: at + 1, to: at + 2, insert: box.checked ? 'x' : ' ' }, userEvent: 'input' })
    })
    return box
  }
}

class Sign extends WidgetType {
  constructor(readonly cls: string, readonly text = '') { super() }
  eq(o: Sign) { return o.cls === this.cls && o.text === this.text }
  toDOM() {
    const s = document.createElement('span')
    s.className = this.cls
    s.textContent = this.text
    return s
  }
}

/** What the system's spell checker should leave alone. */
export const noSpell = { spellcheck: 'false' }
const unchecked = Decoration.mark({ attributes: noSpell })
const frontEnd = (s: EditorState) => frontmatterLength(s.doc.sliceString(0, 8000))

/** The arrow beside a heading that hides or shows its section. It takes no room in the line. */
class Fold extends WidgetType {
  constructor(readonly folded: boolean) { super() }
  eq(o: Fold) { return o.folded === this.folded }
  ignoreEvent() { return true }
  toDOM(view: EditorView) {
    const b = document.createElement('button')
    b.type = 'button'
    b.className = this.folded ? 'cm-fold folded' : 'cm-fold'
    b.setAttribute('aria-label', this.folded ? 'Unfold section' : 'Fold section')
    b.setAttribute('aria-expanded', String(!this.folded))
    b.title = b.getAttribute('aria-label')!
    b.addEventListener('mousedown', (e) => e.preventDefault()) // the cursor stays where it is
    b.addEventListener('click', () => {
      const line = view.state.doc.lineAt(view.posAtDOM(b))
      let folded: { from: number; to: number } | undefined
      foldedRanges(view.state).between(line.from, line.to, (from, to) => { folded = { from, to } })
      const range = folded ?? foldable(view.state, line.from, line.to)
      if (range) view.dispatch({ effects: (folded ? unfoldEffect : foldEffect).of(range) })
    })
    return b
  }
}

const folding = [
  // The card at the top is never folded as a section ("key: x" above "---" reads as a heading),
  // and the cursor never stays inside what was just hidden.
  EditorState.transactionFilter.of((tr) => {
    if (!tr.effects.some((e) => e.is(foldEffect))) return tr
    const front = frontEnd(tr.startState)
    if (tr.effects.some((e) => e.is(foldEffect) && e.value.from < front))
      return { effects: tr.effects.filter((e) => !(e.is(foldEffect) && e.value.from < front)) }
    const head = tr.newSelection.main.head
    for (const e of tr.effects) if (e.is(foldEffect) && head > e.value.from && head <= e.value.to) return [tr, { selection: { anchor: e.value.from }, sequential: true }]
    return tr
  }),
  // A search match or a jump to the very last line of a folded section opens it too.
  EditorState.transactionExtender.of((tr) => {
    if (!tr.selection || tr.docChanged || (tr.isUserEvent('select') && !tr.isUserEvent('select.search'))) return null
    const r = tr.newSelection.main, effects: StateEffect<unknown>[] = []
    foldedRanges(tr.startState).between(r.from, r.to, (from, to) => { if (from < r.to && to >= r.from) effects.push(unfoldEffect.of({ from, to })) })
    return effects.length ? { effects } : null
  }),
]

/** An image shown under the line that embeds it. */
class Picture extends WidgetType {
  constructor(readonly from: string, readonly src: string, readonly embed: boolean) { super() }
  eq(o: Picture) { return o.src === this.src && o.from === this.from }
  toDOM(view: EditorView) {
    const img = document.createElement('img')
    img.className = 'cm-picture'
    img.alt = ''
    img.onload = () => view.requestMeasure()
    if (!this.embed) {
      const p = resolvePath(this.from, this.src)
      img.src = p ? vaultURL(p) : this.src
    } else cards().then((files) => {
      const p = findFile(files, this.from, this.src)
      if (p) img.src = vaultURL(p)
    })
    return img
  }
}

// The fences of a note, parsed once for each version of its text.
const parsed = new WeakMap<object, Fence[]>()
function fenceAt(s: EditorState, pos: number): Fence | null {
  let all = parsed.get(s.doc)
  if (!all) {
    const text = s.doc.toString()
    parsed.set(s.doc, (all = fences(text.slice(frontEnd(s)).replace(/^\uFEFF/, ''))))
  }
  const above = s.doc.lineAt(frontEnd(s)).number - 1, line = s.doc.lineAt(pos).number - 1
  return all.find((f) => f.from + above === line) ?? null
}

/** Run (and Keep output) at the end of a code block's first line. */
class Runner extends WidgetType {
  constructor(readonly path: string, readonly source: string) { super() }
  eq(o: Runner) { return o.source === this.source && o.path === this.path }
  ignoreEvent() { return true }
  updateDOM() { return false }
  toDOM(view: EditorView) {
    const el: BlockButtons = blockButtons(this.path, () => (el.isConnected ? fenceAt(view.state, view.posAtDOM(el)) : null), async (b, output) => {
      // In the editor's own text, so nothing typed is lost, and Ctrl+Z takes it out again.
      const text = view.state.doc.toString()
      const next = keepOutput(text, frontmatterLength(text), b, output)
      if (next === null) throw 'Close the code block first, or run it again if it has changed.'
      let from = 0, end = 0
      while (from < text.length && text[from] === next[from]) from++
      while (end < text.length - from && end < next.length - from && text[text.length - 1 - end] === next[next.length - 1 - end]) end++
      view.dispatch({ changes: { from, to: text.length - end, insert: next.slice(from, next.length - end) } })
    })
    requestAnimationFrame(() => el.refresh()) // on the page now, so it can tell which block it is on
    return el
  }
}

const IMAGE = /\.(png|jpe?g|gif|webp|svg|bmp|avif)$/i
const hide = Decoration.replace({})
const line = (cls: string) => Decoration.line({ class: cls })

/** True if the cursor or selection touches [from, to]. */
const touched = (s: EditorState, from: number, to: number) => s.selection.ranges.some((r) => r.from <= to && r.to >= from)
const onLine = (s: EditorState, pos: number) => { const l = s.doc.lineAt(pos); return touched(s, l.from, l.to) }

function decorate(view: EditorView, path: string): DecorationSet {
  const { state } = view, doc = state.doc, out: Range<Decoration>[] = []
  const lines = (from: number, to: number, cls: string, lo: number, hi: number) => {
    for (let at = doc.lineAt(Math.max(from, lo)).from; at <= Math.min(to, hi);) {
      out.push(line(cls).range(at))
      at = doc.lineAt(at).to + 1
    }
  }
  const conceal = (from: number, to: number) => { if (to > from && doc.lineAt(from).to >= to) out.push(hide.range(from, to)) }
  const picture = (at: number, src: string, embed: boolean) => out.push(Decoration.widget({ widget: new Picture(path, src, embed), side: 1 }).range(doc.lineAt(at).to))

  const front = frontEnd(state)
  for (let at = 0; at < front; at = doc.lineAt(at).to + 1) out.push(Decoration.line({ attributes: noSpell }).range(at))
  const arrow = (pos: number) => {
    const l = doc.lineAt(pos), range = l.from >= front && foldable(state, l.from, l.to)
    if (!range) return
    let folded = false
    foldedRanges(state).between(l.from, l.to, () => { folded = true })
    out.push(line('cm-foldable').range(l.from), Decoration.widget({ widget: new Fold(folded), side: -1 }).range(l.from))
  }

  for (const { from: lo, to: hi } of view.visibleRanges) {
    syntaxTree(state).iterate({
      from: lo, to: hi,
      enter(n) {
        const { name, from, to } = n
        if (name.startsWith('ATXHeading')) { lines(from, to, `cm-h cm-h${name.slice(10)}`, lo, hi); arrow(from) }
        else if (name.startsWith('SetextHeading')) { lines(from, to, `cm-h cm-h${name.slice(13)}`, lo, hi); arrow(from) }
        else if (name === 'HeaderMark') {
          const atx = n.node.parent!.name.startsWith('ATX')
          if (atx && !onLine(state, from)) conceal(from, Math.min(to + 1, doc.lineAt(from).to))
        }
        else if (name === 'Blockquote') lines(from, to, /^>\s*\[!\w/.test(doc.lineAt(from).text) ? 'cm-quote cm-callout' : 'cm-quote', lo, hi)
        else if (name === 'QuoteMark') { if (!onLine(state, from)) conceal(from, Math.min(to + 1, doc.lineAt(from).to)) }
        else if (name === 'FencedCode' || name === 'CodeBlock' || name === 'Table') {
          lines(from, to, 'cm-codeblock', lo, hi)
          const info = name === 'FencedCode' && n.node.getChild('CodeInfo')
          if (info && blockEnding(doc.sliceString(info.from, info.to).split(/\s+/)[0]))
            out.push(Decoration.widget({ widget: new Runner(path, doc.sliceString(from, to)), side: 1 }).range(doc.lineAt(from).to))
          if (name !== 'Table') for (let at = doc.lineAt(Math.max(from, lo)).from; at <= Math.min(to, hi); at = doc.lineAt(at).to + 1) out.push(Decoration.line({ attributes: noSpell }).range(at))
        }
        else if (name === 'ListMark') {
          if (onLine(state, from)) return
          if (n.node.nextSibling?.name === 'Task') conceal(from, to + 1)
          else if (/^[-*+]$/.test(doc.sliceString(from, to))) out.push(Decoration.replace({ widget: new Sign('cm-bullet', '•') }).range(from, to))
        }
        else if (name === 'TaskMarker') {
          if (!onLine(state, from)) out.push(Decoration.replace({ widget: new Checkbox(doc.sliceString(from + 1, from + 2) !== ' ') }).range(from, to))
        }
        else if (name === 'HorizontalRule') {
          if (!onLine(state, from)) out.push(Decoration.replace({ widget: new Sign('cm-rule') }).range(from, to))
        }
        else if (name === 'Emphasis' || name === 'StrongEmphasis' || name === 'Strikethrough' || name === 'InlineCode' || name === 'Highlight') {
          if (name === 'InlineCode') out.push(Decoration.mark({ class: 'cm-code', attributes: noSpell }).range(from, to))
          if (name === 'Highlight') out.push(Decoration.mark({ class: 'cm-mark' }).range(from, to))
          if (!touched(state, from, to)) for (const c of n.node.getChildren(name === 'InlineCode' ? 'CodeMark' : name === 'Highlight' ? 'HighlightMark' : name === 'Strikethrough' ? 'StrikethroughMark' : 'EmphasisMark')) conceal(c.from, c.to)
        }
        else if (name === 'Link') {
          const url = n.node.getChild('URL'), marks = n.node.getChildren('LinkMark')
          if (url) out.push(unchecked.range(url.from, url.to))
          if (!url || marks.length < 2 || marks[1].from <= marks[0].to) return
          out.push(Decoration.mark({ class: 'cm-link', attributes: { 'data-href': doc.sliceString(url.from, url.to).replace(/^<|>$/g, '') } }).range(marks[0].to, marks[1].from))
          if (!touched(state, from, to)) { conceal(from, marks[0].to); conceal(marks[1].from, to) }
        }
        else if (name === 'Wikilink') {
          const [a, b] = n.node.getChildren('WikiMark'), target = doc.sliceString(from, to).replace(/^!?\[\[|\]\]$/g, '').split('|')[0].replace(/\\$/, '').trim()
          if (doc.sliceString(from, from + 1) === '!' && IMAGE.test(target)) picture(from, target, true)
          // With a label the target sits in the opening mark; without one it is the visible text.
          const labelled = doc.sliceString(a.to - 1, a.to) === '|'
          if (labelled) out.push(unchecked.range(a.from, a.to))
          out.push(Decoration.mark({ class: 'cm-link cm-wiki', attributes: { 'data-href': 'orbis-wiki:' + encodeURIComponent(target.split('#')[0]), ...(labelled ? {} : noSpell) } }).range(a.to, b.from))
          if (!touched(state, from, to)) { conceal(a.from, a.to); conceal(b.from, b.to) }
        }
        else if (name === 'Image') {
          const url = n.node.getChild('URL')
          if (url) picture(from, doc.sliceString(url.from, url.to).replace(/^<|>$/g, ''), false)
        }
        else if (name === 'URL' && n.node.parent!.name !== 'Link' && n.node.parent!.name !== 'Image') {
          out.push(Decoration.mark({ class: 'cm-link', attributes: { 'data-href': doc.sliceString(from, to), ...noSpell } }).range(from, to))
        }
      },
    })
  }
  return Decoration.set(out, true)
}

const look = EditorView.theme({
  '.cm-h, .cm-h *': { fontFamily: 'var(--ui)', fontWeight: '800', textDecoration: 'none' },
  '.cm-h': { lineHeight: '1.25' },
  // In the left margin, so the heading does not move; shown on hover, on the cursor's line and while folded.
  '.cm-line.cm-foldable': { position: 'relative' },
  '.cm-fold': { position: 'absolute', right: '100%', top: '0', bottom: '0', width: '20px', margin: 'auto 0', height: '24px', padding: '0', border: '0', borderRadius: '5px', background: 'none', color: 'var(--ink-2)', font: '400 15px/1 var(--ui)', opacity: '0', cursor: 'pointer' },
  '.cm-fold::before': { content: '"▾"' },
  '.cm-fold.folded::before': { content: '"▸"' },
  '.cm-line:hover .cm-fold, &.cm-focused .cm-activeLine .cm-fold, .cm-fold.folded, .cm-fold:focus-visible': { opacity: '1' },
  '.cm-fold:hover': { background: 'var(--sheet-2)', color: 'var(--ink)' },
  '.cm-foldPlaceholder': { background: 'var(--sheet-2)', border: '1px solid var(--line)', color: 'var(--ink-2)', borderRadius: '5px', padding: '0 6px', marginLeft: '8px', cursor: 'pointer' },
  '.cm-h1': { fontSize: '2.1em' },
  '.cm-h2': { fontSize: '1.55em' },
  '.cm-h3': { fontSize: '1.3em' },
  '.cm-h4': { fontSize: '1.12em' },
  '.cm-line.cm-quote': { borderLeft: '3px solid var(--chrome-2)', paddingLeft: '14px', color: 'var(--ink-2)' },
  '.cm-line.cm-callout': { background: 'var(--sheet-2)', color: 'var(--ink)' },
  '.cm-line.cm-codeblock': { fontFamily: 'var(--mono)', fontSize: '.84em', background: 'var(--sheet-2)', padding: '0 10px' },
  // Table header cells are tagged as headings; keep every column the same width.
  '.cm-line.cm-codeblock span': { fontFamily: 'inherit', fontSize: 'inherit' },
  '.cm-content .run-block': { float: 'right', display: 'inline-flex', gap: '4px' },
  // No taller than its line, so the text below doesn't move.
  '.cm-content .run-block button': { font: '600 12.5px/1.35 var(--ui)', padding: '0 8px', color: 'var(--ink-2)', background: 'var(--sheet)', border: '1px solid var(--line)', borderRadius: '6px' },
  '.cm-content .run-block button[hidden]': { display: 'none' },
  '.cm-code': { fontFamily: 'var(--mono)', fontSize: '.88em', background: 'var(--sheet-2)', borderRadius: '4px', padding: '1px 3px' },
  '.cm-mark': { background: 'var(--mark)', borderRadius: '3px' },
  '.cm-link': { color: 'var(--agent)', textDecoration: 'underline', textUnderlineOffset: '3px' },
  '.cm-wiki': { textDecorationStyle: 'dotted' },
  '.cm-task': { width: '17px', height: '17px', margin: '0 9px 0 0', verticalAlign: '-2px', cursor: 'pointer' },
  '.cm-bullet': { color: 'var(--ink-2)', display: 'inline-block', width: '.7em' },
  '.cm-rule': { display: 'inline-block', width: '100%', verticalAlign: 'middle', borderTop: '1px solid var(--line)' },
  '.cm-picture': { display: 'block', maxWidth: '100%', maxHeight: '420px', borderRadius: '8px', margin: '4px 0' },
})

export function live(path: string, to: Follow) {
  return [
    ViewPlugin.fromClass(class {
      decorations: DecorationSet
      constructor(view: EditorView) { this.decorations = decorate(view, path) }
      update(u: ViewUpdate) {
        if (u.docChanged || u.viewportChanged || u.selectionSet || syntaxTree(u.startState) !== syntaxTree(u.state) || foldedRanges(u.startState) !== foldedRanges(u.state)) this.decorations = decorate(u.view, path)
      }
    }, { decorations: (v) => v.decorations }),
    EditorView.domEventHandlers({
      mousedown(e) {
        const link = (e.target as HTMLElement).closest<HTMLElement>('[data-href]')
        if (!link || !(e.ctrlKey || e.metaKey) || e.button !== 0) return false
        e.preventDefault()
        follow(path, link.dataset.href!, to)
        return true
      },
    }),
    folding,
    look,
  ]
}
