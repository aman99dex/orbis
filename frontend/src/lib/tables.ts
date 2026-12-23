// Pipe tables: move between cells, add and remove rows and columns, keep columns lined up.
// Only lines that start with `|` are treated as a table; anything else is left alone.
import { syntaxTree } from '@codemirror/language'
import { EditorSelection, type EditorState } from '@codemirror/state'
import { EditorView, ViewPlugin, type ViewUpdate } from '@codemirror/view'

export type Table = { rows: string[][]; indent: string }

export function splitRow(s: string): string[] {
  const cells: string[] = []
  let cell = ''
  const t = s.trim()
  for (let i = 1; i < t.length; i++) {
    if (t[i] === '\\') cell += t[i] + (t[++i] ?? '')
    else if (t[i] === '|') { cells.push(cell.trim()); cell = '' }
    else cell += t[i]
  }
  if (cell.trim()) cells.push(cell.trim())
  return cells
}

const DASH = /^:?-+:?$/

/** Lines of a table, padded so the pipes line up. Row 1 is the divider. */
export function formatTable({ rows, indent }: Table): string[] {
  const n = Math.max(...rows.map((r) => r.length))
  const width = Array.from({ length: n }, (_, c) => Math.max(3, ...rows.filter((_, i) => i !== 1).map((r) => [...(r[c] ?? '')].length)))
  return rows.map((r, i) => indent + '| ' + width.map((w, c) => {
    const cell = r[c] ?? ''
    if (i !== 1) return cell + ' '.repeat(w - [...cell].length)
    const left = cell.startsWith(':'), right = cell.endsWith(':') && cell.length > 1
    return (left ? ':' : '-') + '-'.repeat(w - 2) + (right ? ':' : '-')
  }).join(' | ') + ' |')
}

/** The table around `pos`: its first and last line numbers and cells. */
function find(s: EditorState, pos: number) {
  const at = s.doc.lineAt(pos)
  const row = /^\s*\|/
  if (!row.test(at.text)) return null
  let a = at.number, b = at.number
  while (a > 1 && row.test(s.doc.line(a - 1).text)) a--
  while (b < s.doc.lines && row.test(s.doc.line(b + 1).text)) b++
  const rows: string[][] = []
  for (let n = a; n <= b; n++) rows.push(splitRow(s.doc.line(n).text))
  if (rows.length < 2 || !rows[1].length || !rows[1].every((c) => DASH.test(c))) return null
  for (let n = syntaxTree(s).resolveInner(at.to, -1); ; n = n.parent!) {
    if (/Code/.test(n.name)) return null
    if (!n.parent) break
  }
  const before = at.text.slice(0, pos - at.from).replace(/\\./g, '')
  const col = Math.max(0, before.split('|').length - 2)
  return { from: s.doc.line(a).from, to: s.doc.line(b).to, table: { rows, indent: /^\s*/.exec(s.doc.line(a).text)![0] }, row: at.number - a, col }
}

export const inTable = (s: EditorState) => !!find(s, s.selection.main.head)

/** Writes the table back with the cursor in (row, col), its cell selected. */
function put(v: EditorView, t: NonNullable<ReturnType<typeof find>>, row: number, col: number) {
  const lines = formatTable(t.table)
  const text = lines.join('\n')
  let at = t.from + lines.slice(0, row).join('\n').length + (row ? 1 : 0)
  const l = lines[row] ?? ''
  let i = l.indexOf('|'), seen = 0
  while (seen < col && ++i < l.length) if (l[i] === '|' && l[i - 1] !== '\\') seen++
  const start = at + i + 2
  const cell = t.table.rows[row]?.[col] ?? ''
  v.dispatch({
    changes: v.state.sliceDoc(t.from, t.to) === text ? undefined : { from: t.from, to: t.to, insert: text },
    selection: EditorSelection.range(start, start + cell.length),
    userEvent: 'input.format', scrollIntoView: true,
  })
}

const run = (edit: (t: NonNullable<ReturnType<typeof find>>, cols: number) => [number, number] | null) => (v: EditorView) => {
  const t = find(v.state, v.state.selection.main.head)
  if (!t) return false
  const cols = Math.max(...t.table.rows.map((r) => r.length))
  for (const r of t.table.rows) while (r.length < cols) r.push('')
  const to = edit(t, cols)
  if (to) put(v, t, ...to)
  return true
}

const blank = (n: number) => Array<string>(n).fill('')

export const nextCell = run((t, cols) => {
  let row = t.row, col = t.col + 1
  if (col >= cols) { col = 0; row++ }
  if (row === 1) row = 2
  if (row >= t.table.rows.length) t.table.rows.push(blank(cols))
  return [row, col]
})
export const prevCell = run((t, cols) => {
  let row = t.row, col = t.col - 1
  if (col < 0) { col = cols - 1; row-- }
  if (row === 1) row = 0
  return row < 0 ? [0, 0] : [row, col]
})
/** Enter goes down a row; on an empty last row it leaves the table. */
export function nextRow(v: EditorView) {
  const t = find(v.state, v.state.selection.main.head)
  if (!t || !v.state.selection.main.empty && v.state.doc.lineAt(v.state.selection.main.from).number !== v.state.doc.lineAt(v.state.selection.main.to).number) return false
  const { rows } = t.table
  if (t.row === rows.length - 1 && t.row > 1 && rows[t.row].every((c) => !c)) {
    const l = v.state.doc.lineAt(v.state.selection.main.head)
    v.dispatch({ changes: { from: l.from, to: l.to }, selection: { anchor: l.from }, userEvent: 'delete' })
    return true
  }
  return run((t, cols) => {
    const row = t.row < 1 ? 2 : t.row + 1
    if (row >= t.table.rows.length) t.table.rows.push(blank(cols))
    return [row, Math.min(t.col, cols - 1)]
  })(v)
}

export const tableCommands: [string, (v: EditorView) => boolean][] = [
  ['Add row below', run((t, cols) => { const at = Math.max(2, t.row + 1); t.table.rows.splice(at, 0, blank(cols)); return [at, t.col] })],
  ['Delete row', run((t) => {
    if (t.row < 2) return null
    t.table.rows.splice(t.row, 1)
    return [Math.min(t.row, t.table.rows.length - 1) === 1 ? 0 : Math.min(t.row, t.table.rows.length - 1), t.col]
  })],
  ['Add column', run((t) => { t.table.rows.forEach((r, i) => r.splice(t.col + 1, 0, i === 1 ? '---' : '')); return [t.row, t.col + 1] })],
  ['Delete column', run((t, cols) => {
    if (cols < 2) return null
    for (const r of t.table.rows) r.splice(t.col, 1)
    return [t.row, Math.min(t.col, cols - 2)]
  })],
]

/** Lines a table's columns up once the cursor leaves it, if it was typed in. */
export const alignOnLeave = ViewPlugin.fromClass(class {
  edited: number | null = null // a position inside the table that changed
  update(u: ViewUpdate) {
    if (this.edited !== null && u.docChanged) this.edited = u.changes.mapPos(this.edited)
    // Text that arrived from disk is left exactly as it is.
    if (u.transactions.some((tr) => tr.docChanged && !['input', 'delete', 'undo', 'redo'].some((e) => tr.isUserEvent(e)))) this.edited = null
    const typed = u.transactions.some((tr) => tr.docChanged && (tr.isUserEvent('input') || tr.isUserEvent('delete')) && !tr.isUserEvent('input.format'))
    if (this.edited !== null && (u.selectionSet || u.docChanged)) {
      const t = find(u.state, this.edited), head = u.state.selection.main.head
      if (!t) this.edited = null
      else if (head < t.from || head > t.to) {
        const at = this.edited
        this.edited = null
        queueMicrotask(() => {
          const t = find(u.view.state, at)
          if (!t) return
          const text = formatTable(t.table).join('\n')
          if (u.view.state.sliceDoc(t.from, t.to) !== text) u.view.dispatch({ changes: { from: t.from, to: t.to, insert: text }, userEvent: 'input.format' })
        })
      }
    }
    if (typed && inTable(u.state)) this.edited = u.state.selection.main.head
  }
})
