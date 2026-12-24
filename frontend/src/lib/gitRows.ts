// Two versions of a file as rows, side by side. Nothing from the app is imported, so
// scripts/logic-parts/git.mjs can run it under plain Node.
import type { Hunk } from './changes'

/** Line numbers start at 1; null where that side has no line. */
export type Row = { a: number | null; old: string; b: number | null; now: string; same: boolean }

export const lines = (s: string) => (s ? s.replace(/\r?\n$/, '').split(/\r?\n/) : [])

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
