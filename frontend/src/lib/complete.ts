// The `/` menu, and completion for [[links]] and #tags.
import { autocompletion, startCompletion, type Completion, type CompletionContext, type CompletionResult } from '@codemirror/autocomplete'
import { syntaxTree } from '@codemirror/language'
import { markdownLanguage } from '@codemirror/lang-markdown'
import type { EditorView } from '@codemirror/view'
import { cards, type Card } from './api'
import { tableCommands, inTable } from './tables'

const IMAGE = /\.(png|jpe?g|gif|webp|svg|bmp|avif)$/i
const PREFIX = /^(\s*)(#{1,6} |[-*+] \[[ xX]\] |[-*+] |\d+[.)] |> )?/

const inCode = (c: CompletionContext) => {
  for (let n: ReturnType<typeof syntaxTree>['topNode'] | null = syntaxTree(c.state).resolveInner(c.pos, -1); n; n = n.parent) {
    if (/Code|Comment|HTML/.test(n.name)) return true
  }
  return false
}

/** Turns the cursor's line into a heading, list item or quote. */
const prefix = (mark: string) => (v: EditorView, _: Completion, from: number, to: number) => {
  v.dispatch({ changes: { from: from - 1, to }, userEvent: 'input.complete' })
  const l = v.state.doc.lineAt(v.state.selection.main.head), m = PREFIX.exec(l.text)!
  const changes = v.state.changes({ from: l.from + m[1].length, to: l.from + m[0].length, insert: mark })
  // Forward mapping: a cursor at the start of the line ends up after the mark.
  v.dispatch({ changes, selection: { anchor: changes.mapPos(v.state.selection.main.head, 1) }, userEvent: 'input.complete' })
}

/** Inserts a block on its own lines; `|` marks where the cursor goes. */
const block = (text: string) => (v: EditorView, _: Completion, from: number, to: number) => {
  const l = v.state.doc.lineAt(from), typed = l.text.slice(0, from - 1 - l.from).trimEnd()
  const before = typed.replace(/^\s*(#{1,6}|[-*+]( \[[ xX]\])?|\d+[.)]|>)$/, '') // an empty item becomes the block
  const start = l.from + before.length
  const above = l.number > 1 && v.state.doc.line(l.number - 1).text.trim()
  const lead = before ? '\n\n' : above ? '\n' : ''
  const at = text.indexOf('‸'), body = text.replace('‸', '')
  v.dispatch({ changes: { from: start, to, insert: lead + body }, selection: { anchor: start + lead.length + (at < 0 ? body.length : at) }, userEvent: 'input.complete' })
}

const image = (v: EditorView, _: Completion, from: number, to: number) => {
  v.dispatch({ changes: { from: from - 1, to, insert: '![[' }, selection: { anchor: from + 2 }, userEvent: 'input.complete' })
  startCompletion(v)
}

const SLASH: [string, Completion['apply']][] = [
  ['Heading 1', prefix('# ')], ['Heading 2', prefix('## ')], ['Heading 3', prefix('### ')],
  ['Bulleted list', prefix('- ')], ['Numbered list', prefix('1. ')], ['To-do list', prefix('- [ ] ')],
  ['Quote', prefix('> ')],
  ['Callout', block('> [!note]\n> ‸')],
  ['Code block', block('```‸\n\n```')],
  ['Table', block('| ‸     |       |\n| ----- | ----- |\n|       |       |')],
  ['Divider', block('---\n‸')],
  ['Maths', block('$$\n‸\n$$')],
  ['Diagram', block('```mermaid\nflowchart LR\n  ‸A --> B\n```')],
  ['Image', image],
]

function slash(c: CompletionContext): CompletionResult | null {
  const m = c.matchBefore(/\/[\w-]*$/)
  if (!m || !/(^|\s)$/.test(c.state.sliceDoc(Math.max(0, m.from - 1), m.from)) || inCode(c)) return null
  const items: [string, Completion['apply']][] = inTable(c.state)
    ? tableCommands.map(([label, run]) => [label, (v: EditorView, _: Completion, from: number, to: number) => {
      v.dispatch({ changes: { from: from - 1, to }, userEvent: 'input.complete' })
      run(v)
    }])
    : SLASH
  return { from: m.from + 1, options: items.map(([label, apply], i) => ({ label, apply, boost: 50 - i })), validFor: /^[\w-]*$/ }
}

let cache: { at: number; list: Promise<Card[]> } | null = null
const files = () => (cache && Date.now() - cache.at < 3000 ? cache : (cache = { at: Date.now(), list: cards() })).list

async function wiki(c: CompletionContext): Promise<CompletionResult | null> {
  const m = c.matchBefore(/!?\[\[[^[\]|\n]*$/)
  if (!m) return null
  const images = m.text.startsWith('!')
  const all = await files()
  const stem = (p: string) => p.slice(p.lastIndexOf('/') + 1).replace(/\.(md|markdown)$/i, '')
  const count = new Map<string, number>()
  for (const f of all) count.set(stem(f.path).toLowerCase(), (count.get(stem(f.path).toLowerCase()) ?? 0) + 1)
  const options = all.filter((f) => !images || IMAGE.test(f.path)).map((f): Completion => {
    const name = stem(f.path), target = count.get(name.toLowerCase()) === 1 ? name : f.path.replace(/\.(md|markdown)$/i, '')
    const label = f.title && !images ? f.title : name
    const insert = label !== target && !images ? `${target}|${label.replace(/[[\]|]/g, ' ')}` : target
    return {
      label, detail: f.path,
      apply(v, _, from, to) {
        const end = v.state.sliceDoc(to, to + 2) === ']]' ? to + 2 : to
        v.dispatch({ changes: { from, to: end, insert: insert + ']]' }, selection: { anchor: from + insert.length + 2 }, userEvent: 'input.complete' })
      },
    }
  })
  return { from: m.from + (images ? 3 : 2), options, validFor: /^[^[\]|\n]*$/ }
}

async function tag(c: CompletionContext): Promise<CompletionResult | null> {
  const m = c.matchBefore(/#[\p{L}\p{N}_/-]+$/u)
  if (!m || !/(^|\s)$/.test(c.state.sliceDoc(Math.max(0, m.from - 1), m.from)) || inCode(c)) return null
  const tags = [...new Set((await files()).flatMap((f) => f.tags ?? []))].sort()
  return { from: m.from + 1, options: tags.map((label) => ({ label, type: 'keyword' })), validFor: /^[\p{L}\p{N}_/-]*$/u }
}

export const completions = [
  autocompletion({ icons: false }),
  [slash, wiki, tag].map((autocomplete) => markdownLanguage.data.of({ autocomplete })),
]
