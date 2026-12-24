import type { Card } from './api'

export type Row = { key: string; path: string; name: string; depth: number; folder: boolean; open: boolean; card?: Card; pin?: boolean }

/** `p` after `from` (a file, or a folder and all under it) became `to`. */
export const moved = (p: string, from: string, to: string) => (p === from ? to : p.startsWith(from + '/') ? to + p.slice(from.length) : p)
export const within = (p: string, folder: string) => p === folder || p.startsWith(folder + '/')

const standard: Record<string, string> = { notes: 'Notes', pages: 'Pages', artifacts: 'Artifacts', pdfs: 'PDFs', images: 'Images', files: 'Files' }
const order = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })
export const parentOf = (p: string) => p.slice(0, Math.max(p.lastIndexOf('/'), 0))

type Node = { folders: Map<string, string>; files: Card[] }

export function buildTree(cards: Card[], folders: string[]): Map<string, Node> {
  const nodes = new Map<string, Node>([['', { folders: new Map(), files: [] }]])
  const dir = (path: string): Node => {
    let n = nodes.get(path)
    if (!n) {
      nodes.set(path, (n = { folders: new Map(), files: [] }))
      const up = parentOf(path), base = path.slice(up ? up.length + 1 : 0)
      dir(up).folders.set(path, (!up && standard[base]) || base)
    }
    return n
  }
  folders.forEach(dir)
  for (const c of cards) dir(parentOf(c.path)).files.push(c)
  return nodes
}

export type Sort = 'name' | 'new' | 'old'

/** The visible rows, top to bottom: folders first (by name), then files in the chosen order; the root's own files lead. */
export function flatten(nodes: Map<string, Node>, closed: Set<string>, sort: Sort = 'name', pins: string[] = []): Row[] {
  const when = sort === 'name' ? 0 : sort === 'new' ? 1 : -1
  const rows: Row[] = []
  const walk = (path: string, depth: number) => {
    const n = nodes.get(path)!
    // The folder's own files come first at the top: below the last folder they would look like part of it.
    const files = () => {
      for (const c of [...n.files].sort((a, b) => when * b.updated.localeCompare(a.updated) || order.compare(a.title, b.title) || order.compare(a.path, b.path)))
        rows.push({ key: 'f:' + c.path, path: c.path, name: c.title, depth, folder: false, open: false, card: c })
    }
    if (!path) files()
    for (const [p, name] of [...n.folders].sort((a, b) => order.compare(a[1], b[1]))) {
      const open = !closed.has(p)
      rows.push({ key: 'd:' + p, path: p, name, depth, folder: true, open })
      if (open) walk(p, depth + 1)
    }
    if (path) files()
  }
  // Pinned files lead, under their own heading. ':' can't be in a file name, so ':pinned' is nobody's folder.
  const all = new Map(pins.length ? [...nodes.values()].flatMap((n) => n.files.map((c) => [c.path, c] as const)) : [])
  const pinned = pins.flatMap((p) => all.get(p) ?? [])
  if (pinned.length) {
    const open = !closed.has(':pinned')
    rows.push({ key: 'pins', path: ':pinned', name: 'Pinned', depth: 0, folder: true, open, pin: true })
    if (open) for (const c of pinned) rows.push({ key: 'p:' + c.path, path: c.path, name: c.title, depth: 1, folder: false, open: false, card: c, pin: true })
  }
  walk('', 0)
  return rows
}
