// How a Markdown note looks while being edited: the card at the top folds into one
// "Properties" line, the page matches the reader, and an empty title says so.
// Only the view changes. The text in the document is never touched.
import { EditorSelection, EditorState, StateEffect, StateField } from '@codemirror/state'
import { Decoration, EditorView, WidgetType } from '@codemirror/view'
import { frontmatterLength } from './changes'

const toggle = StateEffect.define<boolean>()
const open = StateField.define<boolean>({
  create: () => false,
  update: (v, tr) => tr.effects.reduce((v, e) => (e.is(toggle) ? e.value : v), v),
})

/** Where the text starts: just past the closing `---` line, or 0. */
function bodyStart(s: EditorState) {
  const head = s.doc.sliceString(0, 8000), n = frontmatterLength(head)
  return head[n - 1] === '\n' ? n : 0 // nothing after the closing line: leave it unfolded
}

function firstLine(s: EditorState) {
  for (let n = s.doc.lineAt(bodyStart(s)).number; n <= s.doc.lines; n++) if (s.doc.line(n).text.trim()) return s.doc.line(n)
  return null
}

/** Where typing should begin: after an empty heading's "# ", else the first line of text. */
export function startOfText(s: EditorState): number {
  const line = firstLine(s)
  return line && /^#{1,6} ?$/.test(line.text) ? line.to : bodyStart(s)
}

class Properties extends WidgetType {
  constructor(readonly open: boolean) { super() }
  eq(o: Properties) { return o.open === this.open }
  ignoreEvent() { return true }
  toDOM(view: EditorView) {
    const wrap = document.createElement('div')
    wrap.className = 'cm-properties'
    const b = wrap.appendChild(document.createElement('button'))
    b.type = 'button'
    b.className = 'cm-props'
    b.textContent = 'Properties'
    b.setAttribute('aria-expanded', String(this.open))
    b.onclick = () => {
      const end = bodyStart(view.state)
      view.dispatch({ effects: toggle.of(!this.open), selection: this.open && view.state.selection.main.from < end ? { anchor: end } : undefined })
    }
    return wrap
  }
}

class Untitled extends WidgetType {
  toDOM() {
    const s = document.createElement('span')
    s.className = 'cm-untitled'
    s.textContent = 'Title'
    s.setAttribute('aria-hidden', 'true')
    return s
  }
}

const marks = EditorView.decorations.compute(['doc', open], (s) => {
  const out = [], end = bodyStart(s), shown = s.field(open)
  if (end && !shown) out.push(Decoration.replace({ widget: new Properties(false), block: true }).range(0, end - 1))
  if (end && shown) {
    out.push(Decoration.widget({ widget: new Properties(true), block: true, side: -1 }).range(0))
    for (let at = 0; at < end; at = s.doc.lineAt(at).to + 1) out.push(Decoration.line({ class: 'cm-front' }).range(at))
  }
  const title = firstLine(s)
  if (title && /^# ?$/.test(title.text)) out.push(Decoration.widget({ widget: new Untitled(), side: 1 }).range(title.to))
  return Decoration.set(out, true)
})

// While folded, typing, deleting and the cursor stay out of the hidden lines.
// Syncs from disk and undo carry other user events, so they pass.
const guard = EditorState.transactionFilter.of((tr) => {
  const end = bodyStart(tr.startState)
  if (!end || tr.startState.field(open) || tr.effects.some((e) => e.is(toggle))) return tr
  if (!['input', 'delete', 'move', 'select'].some((e) => tr.isUserEvent(e))) return tr
  let hidden = false
  // ponytail: a Replace all that also matches inside the folded card is dropped whole; open Properties first
  tr.changes.iterChangedRanges((from) => { if (from < end) hidden = true })
  if (hidden) return []
  const sel = tr.newSelection
  if (sel.ranges.every((r) => r.from >= end)) return tr
  const ranges = sel.ranges.map((r) => EditorSelection.range(Math.max(r.anchor, end), Math.max(r.head, end)))
  return [tr, { selection: EditorSelection.create(ranges, sel.mainIndex), sequential: true }]
})

// The reader's column (prose.css), so switching between reading and editing doesn't move the page.
const page = EditorView.theme({
  '.cm-scroller': { fontFamily: 'var(--read)', fontSize: 'calc(17px * var(--text-scale, 1))' },
  '.cm-content': { maxWidth: '700px', padding: '24px 32px 120px' },
  '.cm-line': { padding: '0' },
  '.cm-gutters': { display: 'none' },
  '.cm-activeLine': { background: 'transparent' },
  // No height of its own: it sits in the top padding, so the title starts where the reader's does.
  '.cm-properties': { position: 'relative', height: '0' },
  '.cm-props': { position: 'absolute', bottom: '0', left: '-6px', font: '600 14px/1.4 var(--ui)', color: 'var(--ink-2)', background: 'none', padding: '0 6px', borderRadius: '6px' },
  '.cm-props::after': { content: '" ▸"' },
  '.cm-props[aria-expanded="true"]::after': { content: '" ▾"' },
  '.cm-front, .cm-front *': { fontFamily: 'var(--mono) !important', fontSize: '13.5px !important', fontWeight: '400 !important', color: 'var(--ink-2) !important' },
  '.cm-untitled': { color: 'var(--ink-3)', opacity: '.8', pointerEvents: 'none' },
  '@media (max-width: 900px)': { '.cm-content': { padding: '24px 20px 120px' } },
})

export const noteView = [open, marks, guard, page]
