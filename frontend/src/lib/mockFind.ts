// The find, tags and tasks commands for the browser mock (see crates/vault/src/find.rs).
import type { Changed, Listed, Outcome, Query, Task, Unread } from './api'

const kept = new Map<string, string>() // the versions a rewrite replaced

export function findCommands(files: Map<string, string>, write: (path: string, content: string) => void, rev: (s: string) => string): Record<string, (a: any) => unknown> {
  const notes = () => [...files].filter(([p]) => /\.(md|markdown)$/i.test(p)).sort(([a], [b]) => a.localeCompare(b))
  const pattern = (q: Query) => {
    let source = q.regex ? q.text : q.text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
    if (q.word) source = `(?<![\\p{L}\\p{N}_])(?:${source})(?![\\p{L}\\p{N}_])`
    return new RegExp(source, q.case ? 'gu' : 'giu')
  }
  const swap = (s: string, q: Query, w: string) => (q.regex ? s.replace(pattern(q), w) : s.replace(pattern(q), () => w))
  function rewrite(out: Outcome, path: string, next: string, count: number) {
    const id = `${kept.size}-${Date.now()}`
    kept.set(id, files.get(path)!)
    write(path, next)
    out.count += count
    out.changed.push({ path, id, revision: rev(next) })
  }
  const MB = 1 << 20
  // Text with U+FFFD in it plays a file that isn't UTF-8.
  function readable(list: [string, string][], most: number) {
    const unread: Unread[] = []
    const left = (reason: string, path: string) => {
      const u = unread.find((u) => u.reason === reason) ?? unread[unread.push({ reason, count: 0, paths: [] }) - 1]
      if (++u.count <= 100) u.paths.push(path)
      return false
    }
    return { unread, list: list.filter(([p, c]) => (c.length > most * MB ? left(`over ${most} MB`, p) : c.includes('\uFFFD') ? left('not UTF-8 text', p) : true)) }
  }
  const tooBig = 'it is over 8 MB, the most Orbis can edit'
  const outcome = (): Outcome => ({ count: 0, changed: [], skipped: [] })
  const front = (c: string) => c.match(/^---\r?\n[\s\S]*?^tags: *(.*?)\r?$[\s\S]*?^---/m)?.[1].replace(/[[\]]/g, '').split(',').map((t) => t.trim()).filter(Boolean) ?? []
  const inline = /(?<=^|\s)#([\p{L}\p{N}_/-]*[\p{L}_-][\p{L}\p{N}_/-]*)/gmu
  return {
    find: ({ query, with: w }) => {
      const re = pattern(query)
      const code = [...files].filter(([p]) => /\.(ts|js|py|rs|txt)$/i.test(p))
      const { list, unread } = readable([...notes(), ...code], 64)
      const found = list.flatMap(([path, c]) => {
        const hits = c.split('\n').flatMap((line, n) => {
          let at = 0
          const pieces = [...line.matchAll(re)].map((m) => {
            const piece = { pre: line.slice(at, m.index), hit: m[0], new: swap(m[0], { ...query, word: false }, w) }
            at = m.index + m[0].length
            return piece
          })
          return pieces.length ? [{ line: n, pieces, tail: line.slice(at) }] : []
        })
        return hits.length ? [{ path, revision: rev(c), big: c.length > 8 * MB, hits }] : []
      })
      return { files: found, capped: false, unread }
    },
    replace: ({ query, with: w, picks }) => {
      const out = outcome()
      for (const p of picks) {
        const c = files.get(p.path)!
        if (rev(c) !== p.revision) { out.skipped.push({ path: p.path, reason: 'it changed since the preview' }); continue }
        if (c.length > 8 * MB) { out.skipped.push({ path: p.path, reason: tooBig }); continue }
        let count = 0
        const next = c.split('\n').map((line, n) => {
          if (!p.lines.includes(n)) return line
          count += [...line.matchAll(pattern(query))].length
          return swap(line, query, w)
        }).join('\n')
        rewrite(out, p.path, next, count)
      }
      return out
    },
    undo_rewrite: ({ files: list }) => {
      const out = outcome()
      for (const c of list as Changed[]) {
        if (rev(files.get(c.path) ?? '') !== c.revision) out.skipped.push({ path: c.path, reason: 'it was edited afterwards' })
        else rewrite(out, c.path, kept.get(c.id)!, 1)
      }
      return out
    },
    tags: () => {
      const { list, unread } = readable(notes(), 8)
      const tags = new Map<string, { tag: string; paths: string[] }>()
      for (const [p, c] of list) for (const t of [...front(c), ...[...c.matchAll(inline)].map((m) => m[1])]) {
        const e = tags.get(t.toLowerCase()) ?? { tag: t, paths: [] }
        if (!e.paths.includes(p)) e.paths.push(p)
        tags.set(t.toLowerCase(), e)
      }
      return { items: [...tags.values()], capped: false, unread }
    },
    retag: ({ from, to }) => {
      if (to !== null && !/^#?[\p{L}\p{N}_/-]+$/u.test(to)) throw 'a tag is letters, numbers, - and _, with / to nest'
      const out = outcome(), low = String(from).toLowerCase()
      const next = (t: string) => (t.toLowerCase() === low || t.toLowerCase().startsWith(low + '/') ? (to === null ? '' : to.replace(/^#/, '') + t.slice(low.length)) : t)
      for (const [p, c] of notes()) {
        if (c.length > 8 * MB) { out.skipped.push({ path: p, reason: "it is over 8 MB, so it wasn't looked in" }); continue }
        if (c.includes('\uFFFD')) { out.skipped.push({ path: p, reason: "it isn't UTF-8 text" }); continue }
        let count = 0
        const body = c.replace(inline, (all, t) => { const n = next(t); if (n === t) return all; count++; return n && '#' + n })
          .replace(/^tags: *(.*?)$/m, (all, list: string) => {
            const old = list.replace(/[[\]]/g, '').split(',').map((t) => t.trim()).filter(Boolean)
            const now = [...new Set(old.map(next).filter(Boolean))]
            if (old.join() === now.join()) return all
            count++
            return `tags: ${now.join(', ')}`
          })
        if (body !== c) rewrite(out, p, body, count)
      }
      return out
    },
    tasks: (): Listed<Task> => {
      const { list, unread } = readable(notes(), 8)
      return { capped: false, unread, items: list.flatMap(([path, c]) => c.split('\n').flatMap((raw, line) => {
      const m = raw.match(/^[ \t>]*(?:[-*+]|\d+[.)])[ \t]+\[([ xX])\](?:[ \t]+(.*))?$/)
      const due = m?.[2]?.match(/(?:\bdue:\s*|(?:^|\s)@|📅\s*)(\d{4}-\d{2}-\d{2})/)?.[1] ?? ''
      return m ? [{ path, line, raw, text: m[2] ?? '', done: m[1] !== ' ', due }] : []
      })) }
    },
    set_task: ({ path, line, expected, done }) => {
      const lines = files.get(path)!.split('\n')
      if (lines[line] !== expected) throw 'CONFLICT: that line changed; the list has been refreshed'
      lines[line] = expected.replace(/\[[ xX]\]/, done ? '[x]' : '[ ]')
      write(path, lines.join('\n'))
      return null
    },
  }
}
