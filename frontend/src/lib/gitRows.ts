// Two versions of a file as rows, side by side. Nothing from the app is imported, so
// scripts/logic-parts/git.mjs can run it under plain Node.
import type { Hunk } from './changes'

/** Line numbers start at 1; null where that side has no line. */
export type Row = { a: number | null; old: string; b: number | null; now: string; same: boolean }

export const lines = (s: string) => (s ? s.replace(/\r?\n$/, '').split(/\r?\n/) : [])

// Characters that draw nothing, or turn around the ones after them. Two more (U+200C and U+200D)
// belong in Hindi, Persian and emoji, so they are only shown where they are all that differs.
const HIDDEN = /[\x00-\x08\x0B-\x1F\x7F-\x9F\u061C\u200B\u200E\u200F\u202A-\u202E\u2060\u2066-\u2069\uFEFF]/g
const JOINERS = /[\u200C\u200D]/g
const mark = (c: string) => `[U+${c.charCodeAt(0).toString(16).toUpperCase().padStart(4, '0')}]`

/** Text with its hidden characters written out. `other` is what it is compared with. */
export function seen(s: string, other?: string): string {
  const joined = other !== undefined && s !== other && s.replace(JOINERS, '') === other.replace(JOINERS, '')
  return (joined ? s.replace(JOINERS, mark) : s).replace(HIDDEN, mark)
}
/** The same for a name, which is one line. */
export const seenName = (s: string, other?: string) => seen(s, other).replace(/[\n\t]/g, mark)

const ends = (s: string) => {
  const all = s.split('\n').length - 1, crlf = s.split('\r\n').length - 1
  return !all ? '' : !crlf ? 'LF' : crlf === all ? 'CRLF' : 'mixed'
}
/** What changed in the line ends, which the rows leave out. `only`: nothing else did. */
export function endings(old: string, now: string, only: boolean): string {
  const a = ends(old), b = ends(now), which = only ? 'Only the line endings changed' : 'The line endings changed too'
  if (a && b && a !== b) return `${which}, from ${a} to ${b}.`
  if (old && now && old.endsWith('\n') !== now.endsWith('\n')) return now.endsWith('\n') ? 'The last line now ends with a line break.' : 'The last line no longer ends with a line break.'
  return only ? 'Only some line endings changed.' : ''
}

/** Without hunks (the versions are too different to match up) everything old faces everything new. */
export function rows(old: string[], now: string[], hunks: Hunk[] | null): Row[] {
  const out: Row[] = []
  let a = 0, b = 0
  const same = (to: number) => { for (; b < to; a++, b++) out.push({ a: a + 1, old: old[a], b: b + 1, now: now[b], same: true }) }
  for (const h of hunks ?? [{ start: 0, end: now.length, removed: old }]) {
    same(h.start)
    const from = a + h.removed.length
    while (a < from || b < h.end) {
      const l = a < from, r = b < h.end
      out.push({ a: l ? a + 1 : null, old: l ? old[a] : '', b: r ? b + 1 : null, now: r ? now[b] : '', same: false })
      if (l) a++
      if (r) b++
    }
  }
  same(now.length)
  return out
}

/** Splits the rows so that long unchanged stretches can be left out, all but `around` lines beside a change. */
export function fold(all: Row[], around = 3): { hidden: boolean; rows: Row[] }[] {
  const out: { hidden: boolean; rows: Row[] }[] = []
  const add = (hidden: boolean, rows: Row[]) => {
    const last = out.at(-1)
    if (!hidden && last && !last.hidden) last.rows.push(...rows)
    else if (rows.length) out.push({ hidden, rows })
  }
  for (let i = 0; i < all.length;) {
    let j = i
    while (j < all.length && all[j].same === all[i].same) j++
    const from = i + (i ? around : 0), to = j - (j < all.length ? around : 0)
    if (all[i].same && to - from > 2) { add(false, all.slice(i, from)); add(true, all.slice(from, to)); add(false, all.slice(to, j)) }
    else add(false, all.slice(i, j))
    i = j
  }
  return out
}
