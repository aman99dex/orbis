// What the agent panel shows of an agent's words and changes. An agent repeats what it read, and a
// note can be written by anyone, so none of it is trusted. No imports from the app, so
// scripts/ui-logic-check.mjs can run it under plain Node.
import MarkdownIt from 'markdown-it'
// @ts-ignore: plain Node (ui-logic-check) needs the extension
import { diffLines } from './changes.ts'

// Not the reader's renderer: that one shows pictures, Mermaid and other notes. A picture's address
// alone can carry what the agent read to someone else.
const md = new MarkdownIt({ html: false, linkify: true }).disable('image')
md.validateLink = (url) => /^https?:\/\//i.test(url.trim())
md.renderer.rules.link_open = (tokens, i, options, _env, self) => {
  tokens[i].attrSet('title', visible(String(tokens[i].attrGet('href') ?? ''))) // where it goes, whatever it says
  return self.renderToken(tokens, i, options)
}
export const render = (text: string) => md.render(text)

export type Bit = { text: string; hidden?: boolean }
// Characters that show nothing, or change the order of what follows: control and format characters
// (zero width, right-to-left overrides, tags), fillers, those that pick a letter's shape, and line ends other than \n.
const HIDDEN = /[\p{Cc}\p{Cf}\u2028\u2029\u115F\u1160\u3164\uFFA0\u034F\u2800\u17B4\u17B5\u180B-\u180D\u180F\uFE00-\uFE0F\u{E0100}-\u{E01EF}]/u
/** Joins letters in Persian and Hindi, and parts of an emoji. */
const JOINER = /[\u200C\u200D]/
const EMOJI = /\p{Extended_Pictographic}/u

/** The text in pieces, with a name in place of each hidden character. With `ends`, spaces at the end show too. */
export function bits(s: string, ends = false): Bit[] {
  const out: Bit[] = []
  const end = ends ? s.trimEnd().length : s.length
  const add = (text: string, hidden: boolean) => {
    const last = out[out.length - 1]
    if (last && !!last.hidden === hidden) last.text += text
    else out.push(hidden ? { text, hidden } : { text })
  }
  let i = 0, before = ''
  for (const c of s) {
    const joins = JOINER.test(c) && before > '\u02FF' && (s[i + 1] ?? '') > '\u02FF'
      || c === '\uFE0F' && (EMOJI.test(before) || s[i + 1] === '\u20E3') // a picture in colour, or 1 in a box
    if (i >= end && c === ' ') add('·', true)
    else if (i >= end && c === '\t') add('→', true)
    else if (c !== '\t' && c !== '\n' && !joins && HIDDEN.test(c)) add(`U+${c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')}`, true)
    else add(c, false)
    i += c.length
    before = c
  }
  return out
}
/** The same as one string, for labels. */
export const visible = (s: string) => bits(s).map((b) => (b.hidden ? `[${b.text}]` : b.text)).join('')

export type Row = { sign: ' ' | '+' | '-'; text: string } | { gap: number }

/** A change as lines to read, with two lines around each part of it. `before` is null for a new file. */
export function diffRows(before: string | null, after: string): { rows: Row[]; added: number; removed: number } {
  // The end of the last line is no line of its own; it shows only if one side lacks it.
  const sameEnd = !before || !after || before.endsWith('\n') === after.endsWith('\n')
  const split = (s: string) => (s ? (sameEnd ? s.replace(/\n$/, '') : s).split('\n') : [])
  const a = split(before ?? ''), b = split(after)
  // Too different to compare: all of the old, then all of the new.
  const hunks = diffLines(a, b) ?? [{ start: 0, end: b.length, removed: a }]
  const rows: Row[] = []
  let at = 0, added = 0, removed = 0
  const same = (to: number, first: boolean, last: boolean) => {
    const head = first ? 0 : 2, tail = last ? 0 : 2
    const n = to - at - head - tail
    const push = (from: number, end: number) => { for (let i = from; i < end; i++) rows.push({ sign: ' ', text: b[i] }) }
    if (n <= 1) push(at, to)
    else { push(at, at + head); rows.push({ gap: n }); push(to - tail, to) }
  }
  hunks.forEach((h, i) => {
    same(h.start, !i, false)
    for (const text of h.removed) rows.push({ sign: '-', text })
    for (let n = h.start; n < h.end; n++) rows.push({ sign: '+', text: b[n] })
    added += h.end - h.start; removed += h.removed.length
    at = h.end
  })
  if (hunks.length) same(b.length, false, true)
  return { rows, added, removed }
}
