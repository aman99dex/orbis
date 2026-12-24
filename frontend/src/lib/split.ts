// The two sides of the page: what is remembered of them per folder, and how wide they may be.

/** What `orbis-tabs:<folder>` holds. `other` is the side that isn't active; its path is null for Home. */
export type Saved = {
  tabs?: string[]; active?: string | null; other?: { path: string | null; left: boolean } | null; share?: number
  /** The terminal sits beside the page instead of under it, and whether it was in sight. */
  aside?: boolean; terminal?: boolean
}

/** The remembered layout without the files that are gone. */
export function restore(raw: string, have: Set<string>) {
  let last: Saved = {}
  try { last = JSON.parse(raw) ?? {} } catch {}
  const here = (p: unknown): p is string => typeof p === 'string' && have.has(p)
  const tabs = Array.isArray(last.tabs) ? last.tabs.filter(here) : []
  const active = here(last.active) ? last.active : null
  let other = last.other && typeof last.other === 'object' ? { path: last.other.path, left: !!last.other.left } : null
  // Home beside nothing is no split, and a file whose neighbour is gone gets the whole page.
  if (other && other.path !== null && !here(other.path)) other = null
  let alone: string | null = null
  if (other && !active && (last.active || other.path === null)) { alone = other.path; other = null }
  const aside = !!last.aside && !other
  return {
    tabs, active: active ?? alone, other,
    share: typeof last.share === 'number' && last.share > 0 && last.share < 1 ? last.share : 0.5,
    aside, terminal: aside && !!last.terminal,
  }
}

/** The left side's part of `width` pixels: neither side gets narrower than it can be used. */
export function limit(share: number, width: number) {
  const least = Math.min(0.5, 220 / Math.max(width, 1))
  return Math.max(least, Math.min(share, 1 - least))
}

/** The file to put beside `path` when it moves over: the one visited before it, else a neighbouring tab. */
export function companion(path: string, visited: string[], tabs: string[], has: (p: string) => boolean): string | null {
  const ok = (p?: string): p is string => !!p && p !== path && has(p)
  const i = tabs.indexOf(path)
  return visited.findLast(ok) ?? [tabs[i - 1], tabs[i + 1], ...tabs].find(ok) ?? null
}
