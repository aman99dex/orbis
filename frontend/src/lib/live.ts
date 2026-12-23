// Live preview: Markdown looks formatted while it is edited, and the markup shows only
// where the cursor is. Decorations over the visible lines; the text is never changed,
// except when a person clicks a checkbox.
import { syntaxTree } from '@codemirror/language'
import type { MarkdownConfig } from '@lezer/markdown'
import { tags } from '@lezer/highlight'
import { type EditorState, type Range } from '@codemirror/state'
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from '@codemirror/view'
import { cards, vaultURL } from './api'
import { findFile, resolvePath } from './changes'
import { follow, type Follow } from './follow'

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

  for (const { from: lo, to: hi } of view.visibleRanges) {
    syntaxTree(state).iterate({
      from: lo, to: hi,
      enter(n) {
        const { name, from, to } = n
        if (name.startsWith('ATXHeading')) lines(from, to, `cm-h cm-h${name.slice(10)}`, lo, hi)
        else if (name.startsWith('SetextHeading')) lines(from, to, `cm-h cm-h${name.slice(13)}`, lo, hi)
        else if (name === 'HeaderMark') {
          const atx = n.node.parent!.name.startsWith('ATX')
          if (atx && !onLine(state, from)) conceal(from, Math.min(to + 1, doc.lineAt(from).to))
        }
        else if (name === 'Blockquote') lines(from, to, /^>\s*\[!\w/.test(doc.lineAt(from).text) ? 'cm-quote cm-callout' : 'cm-quote', lo, hi)
        else if (name === 'QuoteMark') { if (!onLine(state, from)) conceal(from, Math.min(to + 1, doc.lineAt(from).to)) }
        else if (name === 'FencedCode' || name === 'CodeBlock' || name === 'Table') lines(from, to, 'cm-codeblock', lo, hi)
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
          if (name === 'InlineCode') out.push(Decoration.mark({ class: 'cm-code' }).range(from, to))
          if (name === 'Highlight') out.push(Decoration.mark({ class: 'cm-mark' }).range(from, to))
          if (!touched(state, from, to)) for (const c of n.node.getChildren(name === 'InlineCode' ? 'CodeMark' : name === 'Highlight' ? 'HighlightMark' : name === 'Strikethrough' ? 'StrikethroughMark' : 'EmphasisMark')) conceal(c.from, c.to)
        }
        else if (name === 'Link') {
          const url = n.node.getChild('URL'), marks = n.node.getChildren('LinkMark')
          if (!url || marks.length < 2 || marks[1].from <= marks[0].to) return
          out.push(Decoration.mark({ class: 'cm-link', attributes: { 'data-href': doc.sliceString(url.from, url.to).replace(/^<|>$/g, '') } }).range(marks[0].to, marks[1].from))
          if (!touched(state, from, to)) { conceal(from, marks[0].to); conceal(marks[1].from, to) }
        }
        else if (name === 'Wikilink') {
          const [a, b] = n.node.getChildren('WikiMark'), target = doc.sliceString(from, to).replace(/^!?\[\[|\]\]$/g, '').split('|')[0].replace(/\\$/, '').trim()
          if (doc.sliceString(from, from + 1) === '!' && IMAGE.test(target)) picture(from, target, true)
          out.push(Decoration.mark({ class: 'cm-link cm-wiki', attributes: { 'data-href': 'orbis-wiki:' + encodeURIComponent(target.split('#')[0]) } }).range(a.to, b.from))
          if (!touched(state, from, to)) { conceal(a.from, a.to); conceal(b.from, b.to) }
        }
        else if (name === 'Image') {
          const url = n.node.getChild('URL')
          if (url) picture(from, doc.sliceString(url.from, url.to).replace(/^<|>$/g, ''), false)
        }
        else if (name === 'URL' && n.node.parent!.name !== 'Link' && n.node.parent!.name !== 'Image') {
          out.push(Decoration.mark({ class: 'cm-link', attributes: { 'data-href': doc.sliceString(from, to) } }).range(from, to))
        }
      },
    })
  }
  return Decoration.set(out, true)
}

const look = EditorView.theme({
  '.cm-h, .cm-h *': { fontFamily: 'var(--ui)', fontWeight: '800', textDecoration: 'none' },
  '.cm-h': { lineHeight: '1.25' },
  '.cm-h1': { fontSize: '2.1em' },
  '.cm-h2': { fontSize: '1.55em' },
  '.cm-h3': { fontSize: '1.3em' },
  '.cm-h4': { fontSize: '1.12em' },
  '.cm-line.cm-quote': { borderLeft: '3px solid var(--chrome-2)', paddingLeft: '14px', color: 'var(--ink-2)' },
  '.cm-line.cm-callout': { background: 'var(--sheet-2)', color: 'var(--ink)' },
  '.cm-line.cm-codeblock': { fontFamily: 'var(--mono)', fontSize: '.84em', background: 'var(--sheet-2)', padding: '0 10px' },
  // Table header cells are tagged as headings; keep every column the same width.
  '.cm-line.cm-codeblock span': { fontFamily: 'inherit', fontSize: 'inherit' },
  '.cm-code': { fontFamily: 'var(--mono)', fontSize: '.88em', background: 'var(--sheet-2)', borderRadius: '4px', padding: '1px 3px' },
  '.cm-mark': { background: 'var(--chrome-3)', borderRadius: '3px' },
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
        if (u.docChanged || u.viewportChanged || u.selectionSet || syntaxTree(u.startState) !== syntaxTree(u.state)) this.decorations = decorate(u.view, path)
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
    look,
  ]
}
