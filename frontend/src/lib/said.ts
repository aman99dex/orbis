// What language servers say, made fit to show. They quote files of the folder, which anyone may have written.

/** The most of one explanation that is shown. */
const MOST = 20_000

/** Text to show, and whether it may be read as Markdown. The parser's time grows with the cube of
 *  some repeated signs (`[a](` 2,000 times takes minutes), mostly within one paragraph. */
export function readable(text: string): { text: string; markdown: boolean } {
  text = (text.length > MOST ? text.slice(0, MOST) + '…' : text).replace(/\r\n?/g, '\n').replace(/\n[ \t]+(?=\n)/g, '\n') // the parser doesn't end a paragraph at a line of blanks
  const many = (s: string, sign: RegExp, most: number) => (s.match(sign)?.length ?? 0) > most
  return { text, markdown: !many(text, /[*_]+/g, 600) && !text.split('\n\n').some((p) => many(p, /\]\(/g, 50) || many(p, /[*_]+/g, 200)) }
}

/** One line for a message, with signs that hide or turn text around made visible. The two joiners
 *  stay: many languages are written with them. */
export const visible = (text: string) =>
  text.replace(/\s+/g, ' ').replace(/[\p{Cc}\p{Cf}]/gu, (c) => (c === '\u200c' || c === '\u200d' ? c : '\ufffd'))

type Place = { line: number; character: number }
type Doc = { lines: number; line: (n: number) => { length: number } }
/** A range that is in the text, whatever was sent: one place outside it makes the editor drop them all. */
export function fit(doc: Doc, range?: { start?: Place; end?: Place }): { start: Place; end: Place } {
  const within = (n: unknown, most: number) => Math.min(Math.max(Math.trunc(Number(n)) || 0, 0), most)
  const place = (p?: Place) => {
    const line = within(p?.line, doc.lines - 1), length = doc.line(line + 1).length
    return { line, character: Number(p?.line) > line ? length : within(p?.character, length) }
  }
  const start = place(range?.start), end = place(range?.end)
  return { start, end: end.line < start.line || (end.line === start.line && end.character < start.character) ? start : end }
}
