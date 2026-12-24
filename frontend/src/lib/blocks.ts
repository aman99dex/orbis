// Maths, diagrams and tables drawn in the live editor while the cursor is elsewhere.
// Decorations only: the text is never touched.
import { syntaxTree } from '@codemirror/language'
import { type EditorState, Prec, StateField, type Text } from '@codemirror/state'
import { Decoration, type DecorationSet, EditorView, keymap, ViewPlugin, type ViewUpdate, WidgetType } from '@codemirror/view'
import { frontmatterLength } from './changes'
import { draw, maths, watch } from './enhance'
import { noSpell } from './live'
import { fixRefs, render } from './md'
import { fences } from './runPlan'

type Kind = 'math' | 'mermaid' | 'table'
export type Block = { from: number; to: number; kind: Kind; source: string }

const DELIMITER = /^ {0,3}\|?[ \t]*:?-+:?[ \t]*(\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$/

/** `$$` blocks, mermaid fences and tables, by line. Nothing is found in or across code: the line scan
 *  only knows fences that start a line, and a fence in a list would have its code drawn as maths. */
export function findBlocks(doc: Text): Block[] {
  const out: Block[] = []
  // ponytail: reads every line after each edit (~1 ms for 5,000); use the syntax tree if notes get much longer.
  const text = doc.toString(), lines = text.split('\n')
  const at: number[] = [0]
  for (const l of lines) at.push(at[at.length - 1] + l.length + 1)
  const add = (a: number, b: number, kind: Kind, source: string) => out.push({ from: at[a], to: at[b + 1] - 1, kind, source })
  // The card at the top folds on its own (noteView.ts).
  const body = frontmatterLength(text)
  const above = body ? doc.lineAt(Math.min(body, doc.length)).number - 1 : 0
  // Where code starts and ends is markdown-it's to say: the line scan only knows fences that start a line.
  const code = /```|~~~/.test(text) ? fences(text.slice(body).replace(/^\uFEFF/, '')) : []
  const starts = new Map(code.map((f) => [f.from + above, f]))
  for (let i = above; i < lines.length; i++) {
    const line = lines[i], fence = starts.get(i)
    if (fence) {
      // A diagram is drawn over its own fence, when that starts its line and is closed.
      if (fence.lang === 'mermaid' && fence.prefix !== null && /^ {0,3}[`~]/.test(line)) add(i, above + fence.to - 1, 'mermaid', fence.code.replace(/\n$/, ''))
      i = above + fence.to - 1
    } else if (/^ {0,3}\$\$/.test(line)) {
      const first = line.trim().slice(2)
      let j = i, body: string | null = null
      if (first.endsWith('$$')) body = first.slice(0, -2)
      else if (!first.includes('$$')) {
        for (j = i + 1; j < lines.length && !lines[j].trimEnd().endsWith('$$'); j++);
        if (j < lines.length) body = [first, ...lines.slice(i + 1, j), lines[j].trimEnd().slice(0, -2)].join('\n')
      }
      if (body?.trim()) { add(i, j, 'math', body.trim()); i = j }
    } else if (line.includes('|') && lines[i + 1]?.includes('|') && lines[i + 1].includes('-') && DELIMITER.test(lines[i + 1]) && !/^( {4}|\t)/.test(line)) {
      let j = i + 2
      while (j < lines.length && lines[j].includes('|') && lines[j].trim()) j++
      add(i, j - 1, 'table', lines.slice(i, j).join('\n'))
      i = j - 1
    }
  }
  // Maths or a table that starts outside code must not reach into it either.
  return out.filter((b) => {
    if (b.kind === 'mermaid') return true
    const first = doc.lineAt(b.from).number - 1 - above, last = doc.lineAt(b.to).number - 1 - above
    return !code.some((f) => first < f.to && last >= f.from)
  })
}

/** `$x$` within one line. As in the reader, "$5 and $10" is money. */
export const INLINE = /(?<![\\$])(?:\$\$([^$]+)\$\$|\$(?![\s$])((?:\\.|[^$\\])+?)(?<!\s)\$(?![\d$]))/g

const touched = (s: EditorState, from: number, to: number) => s.selection.ranges.some((r) => r.from <= to && r.to >= from)

// Drawn HTML by theme and source, so leaving a block again shows it at once.
const drawn = new Map<string, { html: string; cls: string; height: number }>()
const dark = matchMedia('(prefers-color-scheme: dark)')

class Drawn extends WidgetType {
  constructor(readonly kind: Kind | 'inline', readonly source: string, readonly path: string) { super() }
  eq(o: Drawn) { return o.kind === this.kind && o.source === this.source }
  get key() { return `${document.documentElement.dataset.theme ?? dark.matches} ${document.documentElement.dataset.look}\n${this.kind}\n${this.source}` }
  get estimatedHeight() { return drawn.get(this.key)?.height ?? -1 }
  ignoreEvent() { return true }
  toDOM(view: EditorView) {
    const box = document.createElement(this.kind === 'inline' ? 'span' : 'div'), key = this.key, hit = drawn.get(key)
    box.className = `cm-drawn cm-drawn-${this.kind}`
    box.addEventListener('mousedown', (e) => {
      if ((e as MouseEvent).button !== 0) return
      e.preventDefault()
      view.focus()
      view.dispatch({ selection: { anchor: view.posAtDOM(box) } })
    })
    box.addEventListener('click', (e) => e.preventDefault()) // a link in a table must not leave the window
    const inner = box.appendChild(document.createElement(this.kind === 'inline' ? 'span' : 'div'))
    if (this.kind === 'mermaid') { inner.className = 'diagram'; inner.dataset.source = this.source; watch() }
    if (hit) { inner.innerHTML = hit.html; inner.className = hit.cls; return box }
    const keep = () => {
      if (drawn.size > 300) drawn.clear()
      drawn.set(key, { html: inner.innerHTML, cls: inner.className, height: this.kind === 'inline' ? -1 : box.offsetHeight })
      view.requestMeasure()
    }
    if (this.kind === 'table') {
      inner.className = 'prose'
      inner.innerHTML = render(this.source) // html is off: the note's own tags come out as text
      fixRefs(inner, this.path)
      requestAnimationFrame(() => view.requestMeasure())
    } else if (this.kind === 'mermaid') {
      inner.textContent = this.source
      // Drawn once it is on the page: the colours and font come from there.
      requestAnimationFrame(() => { if (inner.isConnected) draw(inner, this.source).then(keep, () => {}) })
    } else {
      inner.className = this.kind === 'math' ? 'math block' : 'math'
      inner.textContent = this.source
      maths(inner).then(keep, () => {})
    }
    return box
  }
}

function blockSet(s: EditorState, blocks: Block[], path: string): DecorationSet {
  const out = []
  for (const b of blocks) {
    if (!touched(s, b.from, b.to)) out.push(Decoration.replace({ widget: new Drawn(b.kind, b.source, path), block: true }).range(b.from, b.to))
    // Open for editing: TeX and diagram source are not prose.
    else if (b.kind !== 'table') for (let at = b.from; at <= b.to; at = s.doc.lineAt(at).to + 1) out.push(Decoration.line({ attributes: noSpell }).range(at))
  }
  return Decoration.set(out)
}

function inlineSet(view: EditorView, blocks: Block[], path: string): DecorationSet {
  const { state } = view, out = []
  for (const { from, to } of view.visibleRanges) {
    for (let at = from; at <= to;) {
      const line = state.doc.lineAt(at)
      at = line.to + 1
      if (!line.text.includes('$') || blocks.some((b) => line.from <= b.to && line.to >= b.from)) continue
      for (const m of line.text.matchAll(INLINE)) {
        const a = line.from + m.index, b = a + m[0].length
        let code = false
        for (let n: { name: string; parent: any } | null = syntaxTree(state).resolveInner(a, 1); n; n = n.parent)
          if (/^(FencedCode|CodeBlock|InlineCode|URL)$/.test(n.name)) code = true
        if (!code) out.push((touched(state, a, b) ? Decoration.mark({ attributes: noSpell }) : Decoration.replace({ widget: new Drawn('inline', (m[1] ?? m[2]).trim(), path) })).range(a, b))
      }
    }
  }
  return Decoration.set(out, true)
}

export function drawnBlocks(path: string) {
  const field = StateField.define<{ blocks: Block[]; deco: DecorationSet }>({
    create(s) { const blocks = findBlocks(s.doc); return { blocks, deco: blockSet(s, blocks, path) } },
    update(v, tr) {
      if (!tr.docChanged && !tr.selection) return v
      const blocks = tr.docChanged ? findBlocks(tr.state.doc) : v.blocks
      return { blocks, deco: blockSet(tr.state, blocks, path) }
    },
    provide: (f) => EditorView.decorations.from(f, (v) => v.deco),
  })
  // Up and Down would step over a drawn block; step into it instead.
  const into = (step: 1 | -1) => (v: EditorView) => {
    const sel = v.state.selection.main
    if (!sel.empty) return false
    const end = v.moveToLineBoundary(sel, step > 0).head, line = v.state.doc.lineAt(end)
    if (end !== (step > 0 ? line.to : line.from)) return false // a wrapped row of the same line remains
    const n = line.number + step
    if (n < 1 || n > v.state.doc.lines) return false
    const next = v.state.doc.line(n)
    const b = v.state.field(field).blocks.find((b) => (step > 0 ? b.from === next.from : b.to === next.to))
    if (!b) return false
    v.dispatch({ selection: { anchor: step > 0 ? b.from : v.state.doc.lineAt(b.to).from }, scrollIntoView: true, userEvent: 'select' })
    return true
  }
  return [
    field,
    ViewPlugin.fromClass(class {
      decorations: DecorationSet
      constructor(view: EditorView) { this.decorations = inlineSet(view, view.state.field(field).blocks, path) }
      update(u: ViewUpdate) {
        if (u.docChanged || u.viewportChanged || u.selectionSet || syntaxTree(u.startState) !== syntaxTree(u.state)) this.decorations = inlineSet(u.view, u.state.field(field).blocks, path)
      }
    }, { decorations: (v) => v.decorations }),
    Prec.high(keymap.of([{ key: 'ArrowDown', run: into(1) }, { key: 'ArrowUp', run: into(-1) }])),
    EditorView.theme({
      '.cm-drawn': { cursor: 'text' },
      '.cm-drawn-inline': { display: 'inline-block', contain: 'paint' }, // nothing paints over code (see prose.css)
      '.cm-drawn-math, .cm-drawn-mermaid, .cm-drawn-table': { padding: '4px 0', overflowX: 'auto' },
      '.cm-drawn .math.block': { textAlign: 'center' },
      '.cm-drawn .diagram': { textAlign: 'center' },
      '.cm-drawn .diagram svg': { maxWidth: '100%', height: 'auto' },
      '.cm-drawn .diagram.failed': { textAlign: 'left', font: '600 14.5px/1.4 var(--ui)', color: 'var(--danger)', whiteSpace: 'pre-wrap' },
      '.cm-drawn .prose': { padding: '0', margin: '0', maxWidth: 'none', font: 'inherit', zoom: '1' },
      '.cm-drawn .prose .table': { margin: '0' },
    }),
  ]
}
