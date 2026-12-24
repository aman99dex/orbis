// Pure logic behind the reader and slides. No imports from the app, so
// scripts/ui-logic-check.mjs can run it under plain Node.
import type MarkdownIt from 'markdown-it'
type Md = InstanceType<typeof MarkdownIt>

/** Length of the frontmatter block at the top (BOM and closing line included), or 0.
 *  A note that merely opens with a horizontal rule has none: every line must look like YAML,
 *  and a heading between two rules (a YAML comment) isn't a property. */
export function frontmatterLength(s: string): number {
  const m = s.match(/^\uFEFF?---[ \t]*\r?\n(?:([\s\S]*?)\r?\n)??---[ \t]*(?:\r?\n|$)/)
  if (!m) return 0
  const lines = (m[1] ?? '').split(/\r?\n/).filter((l) => l.trim() && !l.startsWith('#'))
  const key = /^[^\s:#-][^:]*:(\s|$)/
  const yaml = !(m[1] ?? '').trim() || (lines.length > 0 && key.test(lines[0]) && lines.every((l) => key.test(l) || /^(\s|-(\s|$))/.test(l)))
  return yaml ? m[0].length : 0
}

export const stripFrontmatter = (s: string) => s.slice(frontmatterLength(s)).replace(/^\uFEFF/, '')

/** How many lines of the file come before the body. */
export const bodyOffset = (content: string) => content.split('\n').length - stripFrontmatter(content).split('\n').length

/** Current lines [start, end) replaced `removed`; start == end is a pure removal. */
export type Hunk = { start: number; end: number; removed: string[] }

/** Myers line diff. Null when the files differ too much to be worth marking. */
export function diffLines(a: string[], b: string[], maxEdits = 1500): Hunk[] | null {
  let pre = 0, post = 0
  while (pre < a.length && pre < b.length && a[pre] === b[pre]) pre++
  while (post < a.length - pre && post < b.length - pre && a[a.length - 1 - post] === b[b.length - 1 - post]) post++
  const A = a.slice(pre, a.length - post), B = b.slice(pre, b.length - post)
  const N = A.length, M = B.length
  if (!N && !M) return []
  if (!N || !M) return [{ start: pre, end: pre + M, removed: A }]

  const max = Math.min(N + M, maxEdits), off = max + 1
  const v = new Int32Array(2 * max + 3)
  const trace: Int32Array[] = [] // v[-d..d] after each step
  let found = -1
  for (let d = 0; d <= max && found < 0; d++) {
    for (let k = -d; k <= d; k += 2) {
      let x = k === -d || (k !== d && v[off + k - 1] < v[off + k + 1]) ? v[off + k + 1] : v[off + k - 1] + 1
      let y = x - k
      while (x < N && y < M && A[x] === B[y]) { x++; y++ }
      v[off + k] = x
      if (x >= N && y >= M) { found = d; break }
    }
    trace.push(v.slice(off - d, off + d + 1))
  }
  if (found < 0) return null

  const ops: { at: number; del?: string }[] = [] // at = position in B
  for (let d = found, x = N, y = M; d > 0; d--) {
    const prev = trace[d - 1], at = (k: number) => prev[k + d - 1]
    const k = x - y
    const down = k === -d || (k !== d && at(k - 1) < at(k + 1))
    const pk = down ? k + 1 : k - 1
    x = at(pk)
    y = x - pk
    ops.push(down ? { at: y } : { at: y, del: A[x] })
  }

  const hunks: Hunk[] = []
  for (let i = ops.length - 1; i >= 0; i--) {
    const op = ops[i], pos = op.at + pre
    let h = hunks[hunks.length - 1]
    if (!h || h.end !== pos) hunks.push((h = { start: pos, end: pos, removed: [] }))
    if (op.del === undefined) h.end++
    else h.removed.push(op.del)
  }
  return hunks
}

export type Block = { changed: boolean; removed: string }

/** Which top-level blocks (line ranges) an edit touched, and the removed text to show before each. */
export function markBlocks(ranges: [number, number][], hunks: Hunk[], lines: string[]): { blocks: Block[]; tail: string } {
  const blocks: Block[] = ranges.map(() => ({ changed: false, removed: '' }))
  const join = (x: string, y: string) => (x ? `${x}\n${y}` : y)
  let tail = ''
  for (const h of hunks) {
    for (let n = h.start; n < h.end; n++) {
      if (!lines[n]?.trim()) continue
      const i = ranges.findIndex(([s, e]) => n >= s && n < e)
      if (i >= 0) blocks[i].changed = true
    }
    const gone = h.removed.join('\n').replace(/^\s*\n|\n\s*$/g, '')
    if (!gone.trim()) continue
    const i = ranges.findIndex(([, e]) => e > h.start)
    if (i >= 0) blocks[i].removed = join(blocks[i].removed, gone)
    else tail = join(tail, gone)
  }
  return { blocks, tail }
}

const taskLine = /^(\uFEFF?\s*(?:(?:>|[-*+]|\d+[.)])\s*)*(?:[-*+]|\d+[.)])\s+\[)([ xX])(\])/

/** Flip the checkbox on line `n` of the file, leaving every other byte alone. Null if that line isn't one. */
export function toggleTask(content: string, n: number, on: boolean): string | null {
  const lines = content.split('\n')
  if (!taskLine.test(lines[n] ?? '')) return null
  lines[n] = lines[n].replace(taskLine, (_, a, _b, c) => a + (on ? 'x' : ' ') + c)
  return lines.join('\n')
}

/** `- [ ]` items become checkboxes carrying their line in the body. Code fences never reach here. */
export function tasks(md: Md) {
  md.core.ruler.after('inline', 'tasks', (state) => {
    const t = state.tokens
    for (let i = 2; i < t.length; i++) {
      if (t[i].type !== 'inline' || t[i - 1].type !== 'paragraph_open' || t[i - 2].type !== 'list_item_open') continue
      const first = t[i].children?.[0]
      const m = first?.type === 'text' ? first.content.match(/^\[([ xX])\](\s+|$)/) : null
      if (!m || !t[i].map) continue
      first!.content = first!.content.slice(m[0].length)
      const html = (content: string) => Object.assign(new state.Token('html_inline', '', 0), { content })
      t[i].children!.unshift(html(`<label><input type="checkbox" data-line="${t[i].map![0]}"${m[1] === ' ' ? '' : ' checked'}> <span>`))
      t[i].children!.push(html('</span></label>'))
      t[i - 2].attrJoin('class', 'task')
    }
  })
}

export const slug = (s: string) => s.trim().toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, '').replace(/\s/g, '-')

/** GitHub-style heading ids, prefixed so they can't collide with the app's own. */
export function anchors(md: Md) {
  md.core.ruler.push('anchors', (state) => {
    const seen = new Map<string, number>()
    state.tokens.forEach((t, i) => {
      if (t.type !== 'heading_open') return
      const s = slug((state.tokens[i + 1].children ?? []).filter((c) => c.type === 'text' || c.type === 'code_inline').map((c) => c.content).join(''))
      const n = seen.get(s) ?? 0
      seen.set(s, n + 1)
      t.attrSet('id', `h-${n ? `${s}-${n}` : s}`)
    })
  })
}

/** Split on lines that are exactly `---`; with none, before each `#`/`##` heading. Code fences don't count. */
export function splitSlides(body: string): string[] {
  const lines = body.split(/\r?\n/)
  const rules: number[] = [], heads: number[] = []
  let fence = '', comment = false // nothing inside code or a `<!-- ... -->` block starts a slide
  lines.forEach((l, i) => {
    if (comment) { comment = !l.includes('-->'); return }
    if (!fence && /^ {0,3}<!--/.test(l) && !l.includes('-->') && lines.slice(i).some((x) => x.includes('-->'))) { comment = true; return }
    const f = l.match(/^ {0,3}(`{3,}|~{3,})/)?.[1]
    if (fence) { if (f && f[0] === fence[0] && f.length >= fence.length && l.trim() === f) fence = '' }
    else if (f) fence = f
    else if (i && /^---[ \t]*$/.test(l)) rules.push(i)
    else if (i && /^#{1,2}\s/.test(l)) heads.push(i)
  })
  const cuts = rules.length ? rules : heads
  const skip = rules.length ? 1 : 0
  return [0, ...cuts]
    .map((from, n) => lines.slice(n ? from + skip : 0, cuts[n] ?? lines.length).join('\n').trim())
    .filter(Boolean)
}

const agents: Record<string, string> = { 'claude-code': 'Claude Code', cursor: 'Cursor', codex: 'Codex' }
export const agentName = (by: string) => agents[by.toLowerCase()] ?? by

/** "just now", "2 min ago", "Today, 14:10", "Yesterday, 14:10", "3 Dec, 14:10". */
export function ago(at: Date, now = new Date()): string {
  const s = (now.getTime() - at.getTime()) / 1000
  if (s < 60) return 'just now'
  if (s < 3600) return `${Math.floor(s / 60)} min ago`
  const time = at.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })
  const days = Math.round((new Date(now).setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / 86400000)
  if (days <= 0) return `Today, ${time}`
  if (days === 1) return `Yesterday, ${time}`
  return `${at.toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: at.getFullYear() === now.getFullYear() ? undefined : 'numeric' })}, ${time}`
}

/** The sentence form: "2 minutes ago". */
export function since(at: Date, now = new Date()): string {
  const s = (now.getTime() - at.getTime()) / 1000
  if (s < 60) return 'just now'
  const [n, unit] = s < 3600 ? [s / 60, 'minute'] as const : s < 86400 ? [s / 3600, 'hour'] as const : [s / 86400, 'day'] as const
  return new Intl.RelativeTimeFormat('en').format(-Math.floor(n), unit)
}

/** Resolve a link found in `from` to a vault path, or null if it leaves the vault. */
export function resolvePath(from: string, href: string): string | null {
  if (/^[a-z][a-z0-9+.-]*:/i.test(href) || href.startsWith('#')) return null
  href = href.split('#')[0].split('?')[0]
  try { href = decodeURIComponent(href) } catch {}
  if (!href) return null
  const parts = href.startsWith('/') ? [] : from.split('/').slice(0, -1)
  for (const seg of href.split('/')) {
    if (seg === '' || seg === '.') continue
    if (seg === '..') { if (!parts.length) return null; parts.pop() } else parts.push(seg)
  }
  return parts.join('/') || null
}

/** The file a `[[name]]` means: relative to the note, then from the root, then by name anywhere, then by title. */
export function findFile(files: { path: string; title: string; aliases?: string[] }[], from: string, name: string): string | null {
  const n = name.trim().replace(/\\/g, '/').toLowerCase()
  if (!n) return null
  const near = resolvePath(from.toLowerCase(), n.split('/').map(encodeURIComponent).join('/'))
  const bare = (p: string) => p.replace(/\.(md|markdown|html?|txt)$/, '')
  const tests: ((path: string, title: string, aliases?: string[]) => boolean)[] = [
    (p) => p === near, (p) => bare(p) === near,
    (p) => p === n, (p) => bare(p) === n,
    (p) => p.endsWith(`/${n}`), (p) => bare(p).endsWith(`/${n}`),
    (_, t) => t === n,
    (_, __, al) => !!al?.some((a) => a.toLowerCase() === n),
  ]
  for (const test of tests) {
    const hit = files.find((f) => test(f.path.toLowerCase(), f.title.toLowerCase(), f.aliases))
    if (hit) return hit.path
  }
  return null
}

/** `[[name#heading|label]]` and `![[image.png|300]]` as an inline rule, so code is never touched. */
export function wikilinks(md: Md) {
  md.inline.ruler.before('link', 'wikilink', (state, silent) => {
    const m = /^(!?)\[\[([^[\]\n]+)\]\]/.exec(state.src.slice(state.pos, state.posMax))
    if (!m) return false
    const bar = m[2].indexOf('|')
    // Inside a table the pipe is written `\|`.
    const target = (bar < 0 ? m[2] : m[2].slice(0, bar)).replace(/\\$/, '').trim()
    const label = bar < 0 ? '' : m[2].slice(bar + 1).trim()
    const [name, hash = ''] = target.split(target.includes('#') ? /#(.*)/ : /(?=\^)(.*)/).filter((s, i) => i !== 2)
    if (!name && !hash) return false
    if (!silent) {
      if (m[1] && /\.(png|jpe?g|gif|webp|svg|bmp|avif|excalidraw)$/i.test(name)) {
        const t = state.push('wiki_image', 'img', 0)
        t.meta = { name: name.trim(), label }
      } else {
        const frag = hash ? '#' + encodeURIComponent(hash.trim()) : ''
        const open = state.push('link_open', 'a', 1)
        open.attrs = [['href', name.trim() ? `orbis-wiki:${encodeURIComponent(name.trim())}${frag}` : frag]]
        if (m[1]) open.attrSet('data-transclude', '') // obsidian.ts shows the note here
        state.push('text', '', 0).content = label || target.replace(/^#/, '')
        state.push('link_close', 'a', -1)
      }
    }
    state.pos += m[0].length
    return true
  })
  md.renderer.rules.wiki_image = (tokens, i) => {
    const { name, label } = tokens[i].meta as { name: string; label: string }, size = /^(\d+)(?:x(\d+))?$/.exec(label)
    const esc = md.utils.escapeHtml
    return `<img data-embed="${esc(name)}" alt="${esc(size || !label ? name : label)}"${size ? ` width="${size[1]}"${size[2] ? ` height="${size[2]}"` : ''}` : ''}>`
  }
}

/** A form reloading the same file keeps what was typed and not yet saved; everything else follows the file. */
export function keepEdits<T extends Record<string, unknown>>(typed: T, loaded: T | null, next: T): T {
  if (!loaded) return next
  const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b)
  return Object.fromEntries(Object.keys(next).map((k) => [k, same(typed[k], loaded[k]) ? next[k] : typed[k]])) as T
}

/** `next` (joined with \n) with the line endings of `old`: untouched and edited lines keep theirs, new ones get the commonest. */
export function keepEndings(old: string, next: string): string {
  const parts = old.split(/(\r\n|\r|\n)/)
  const ends = parts.filter((_, i) => i % 2)
  const count = (e: string) => ends.filter((x) => x === e).length
  const most = ['\n', '\r\n', '\r'].sort((a, b) => count(b) - count(a))[0]
  if (count(most) === ends.length) return next.replace(/\n/g, most)
  const was = parts.filter((_, i) => !(i % 2)), now = next.split('\n')
  const own: (string | undefined)[] = []
  let a = 0, b = 0
  for (const h of [...(diffLines(was, now) ?? [{ start: 0, end: now.length, removed: was }]), { start: now.length, end: now.length, removed: [] }]) {
    while (b < h.start) own[b++] = ends[a++]
    // Lines replaced one for one are edits of the same lines.
    for (let k = 0; k < h.removed.length && b + k < h.end; k++) own[b + k] = ends[a + k]
    a += h.removed.length
    b = h.end
  }
  const end = (i: number) => (i < now.length - 1 ? (own[i] ?? most) : '')
  // A lone \r right before a \n would read as one line end and swallow the empty line between them.
  return now.map((line, i) => line + (end(i) === '\r' && now[i + 1] === '' && end(i + 1) === '\n' ? '\r\n' : end(i))).join('')
}
