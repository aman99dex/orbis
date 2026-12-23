// Slide syntax and the theme line: pure, so scripts/ui-logic-check.mjs can run it.
// @ts-ignore: plain Node (ui-logic-check) needs the extension
import { frontmatterLength } from './changes.ts'

/** A run of Markdown in one column; `step` segments appear on their own keypress. */
export type Segment = { col: number; step: boolean; md: string }
export type Slide = { head: string; segments: Segment[]; notes: string; layout: '' | 'title' | 'image' }

const fenceOpen = /^ {0,3}(`{3,}|~{3,})/

type Line = { text: string; code: boolean; mark?: 'step' | 'col' }

/** Lines of the slide with comments taken out, and what the `notes:` comments said. */
function scan(src: string): { lines: Line[]; notes: string[] } {
  const lines: Line[] = [], notes: string[] = []
  let fence = '', comment: string[] | null = null
  const all = src.split(/\r?\n/)
  const lastEnd = all.findLastIndex((x) => x.includes('-->'))
  for (let i = 0; i < all.length; i++) {
    let l = all[i]
    if (!comment && !fence && /^ {0,3}<!--/.test(l) && i <= lastEnd) {
      comment = []
      l = l.replace(/^ {0,3}<!--/, '')
    }
    if (comment) {
      const end = l.indexOf('-->')
      if (end < 0) { comment.push(l); continue }
      comment.push(l.slice(0, end))
      const body = comment.join('\n').trim()
      comment = null
      if (body === 'step') lines.push({ text: '', code: false, mark: 'step' })
      else if (/^notes?:/i.test(body)) notes.push(body.replace(/^notes?:\s*/i, ''))
      l = l.slice(end + 3)
      if (l.trim()) lines.push({ text: l.trimStart(), code: false })
      continue
    }
    const f = l.match(fenceOpen)?.[1]
    if (fence) {
      if (f && f[0] === fence[0] && f.length >= fence.length && l.trim() === f) fence = ''
      lines.push({ text: l, code: true })
    } else if (f) { fence = f; lines.push({ text: l, code: true }) }
    else if (/^\|\|\|[ \t]*$/.test(l)) lines.push({ text: '', code: false, mark: 'col' })
    else lines.push({ text: l, code: false })
  }
  return { lines, notes }
}

/** Markdown for the reader of an export: the slide-only marks go, everything else stays. */
export const stripSlideComments = (body: string) => scan(body).lines.map((l) => l.text).join('\n')

export function parseSlide(src: string): Slide {
  const { lines, notes } = scan(src)
  // A last paragraph that opens with `Note:` is for the speaker.
  let end = lines.length
  while (end && !lines[end - 1].text.trim()) end--
  let start = end
  while (start && lines[start - 1].text.trim() && !lines[start - 1].code) start--
  if (start < end && !lines[start].code && /^notes?:/i.test(lines[start].text)) {
    const said = lines.splice(start, end - start).map((l) => l.text)
    said[0] = said[0].replace(/^notes?:\s*/i, '')
    notes.push(said.join('\n'))
  }

  const text = lines.filter((l) => !l.mark && l.text.trim())
  const heading = (l: Line) => !l.code && /^#{1,6}\s/.test(l.text)
  const layout = text.length && text.every(heading) ? 'title'
    : text.length === 1 && /^\s*(!\[[^\]]*\]\([^)]*\)|!\[\[[^\]]+\]\])\s*$/.test(text[0].text) ? 'image' : ''

  // With columns, an opening heading spans them all.
  let head = ''
  if (lines.some((l) => l.mark === 'col')) {
    const first = lines.findIndex((l) => l.mark || l.text.trim())
    if (first >= 0 && heading(lines[first])) head = lines.splice(first, 1)[0].text
  }

  const segments: Segment[] = []
  let col = 0, step = false, md: string[] = []
  const cut = () => {
    if (md.join('').trim()) { segments.push({ col, step, md: md.join('\n') }); step = false }
    md = []
  }
  for (const l of lines) {
    if (l.mark === 'step') { cut(); step = true }
    else if (l.mark === 'col') { cut(); col++ }
    // `+` items reveal one by one; the invisible mark finds them again in the HTML.
    else md.push(!l.code && /^\s*\+\s+(?!```|~~~)\S/.test(l.text) ? `${l.text.trimEnd()} \u2063` : l.text)
  }
  cut()
  return { head, segments, notes: notes.join('\n\n').trim(), layout }
}

export const themes = [
  { id: '', name: 'Same as app' },
  { id: 'light', name: 'Light' },
  { id: 'dark', name: 'Dark' },
  { id: 'lilac', name: 'Lilac' },
  { id: 'paper', name: 'Paper' },
  { id: 'blueprint', name: 'Blueprint' },
]

const themeLine = /^theme:[ \t]*["']?([\w-]*)["']?[ \t]*$/m

export function themeOf(content: string): string {
  const id = content.slice(0, frontmatterLength(content)).replace(/\r/g, '').match(themeLine)?.[1] ?? ''
  return themes.some((t) => t.id === id) ? id : ''
}

/** The file with its `theme:` line set (or removed for ''), every other byte left alone. */
export function withTheme(content: string, id: string): string {
  const n = frontmatterLength(content)
  const eol = content.includes('\r\n') ? '\r\n' : '\n'
  if (!n) {
    const bom = content.startsWith('\uFEFF') ? '\uFEFF' : ''
    return id ? `${bom}---${eol}theme: ${id}${eol}---${eol}${content.slice(bom.length)}` : content
  }
  let fm = content.slice(0, n)
  const has = /^theme:[^\r\n]*(\r?\n)/m
  if (has.test(fm)) fm = fm.replace(has, id ? `theme: ${id}$1` : '')
  else if (id) fm = fm.replace(/^(\uFEFF?---[ \t]*\r?\n)/, `$1theme: ${id}${eol}`)
  return fm + content.slice(n)
}
