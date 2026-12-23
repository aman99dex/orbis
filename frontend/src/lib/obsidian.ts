// Obsidian habits in the reader: %%comments%%, ^block ids and ![[note]] embeds.
// No imports from the app, so scripts/ui-logic-check.mjs can run it under plain Node.
import type MarkdownIt from 'markdown-it'
type Md = InstanceType<typeof MarkdownIt>

// Whichever starts first wins: a code fence, inline code, a comment (%% or HTML, which slides
// use for steps and notes) or the ||| between slide columns.
const PARTS = /(^ {0,3}(`{3,}|~{3,})[^\n]*(?:\n[\s\S]*?(?:^ {0,3}\2[`~]*[ \t]*$|(?![\s\S])))?)|(`+)(?:(?!\3)[^\n])+?\3|%%[\s\S]*?%%|<!--|^\|\|\|[ \t]*$/gm

/** Comments leave only their line breaks, so line numbers (checkboxes, edit marks) still hold.
 *  A `%%` with no partner is text. */
export function hideComments(s: string): string {
  if (!/%%|<!--|\|\|\|/.test(s)) return s
  let out = '', at = 0, closed = true
  PARTS.lastIndex = 0
  for (let m; (m = PARTS.exec(s)); ) {
    let end = PARTS.lastIndex
    if (m[0] === '<!--') {
      // By hand: a pattern would look for the missing end again from every opening.
      const i = closed ? s.indexOf('-->', end) : -1
      if (i < 0) { closed = false; continue }
      end = PARTS.lastIndex = i + 3
    } else if (!/^(%%|\|\|\|)/.test(m[0])) continue
    out += s.slice(at, m.index) + s.slice(m.index, end).replace(/[^\n]/g, '')
    at = end
  }
  return out + s.slice(at)
}

const BLOCK_ID = /(?:^|[ \t]+)\^([A-Za-z0-9-]+)[ \t]*$/

export function obsidian(md: Md) {
  md.core.ruler.after('normalize', 'comments', (state) => { state.src = hideComments(state.src) })
  // "text ^id" hides the marker and makes the block a link target.
  md.core.ruler.after('inline', 'blockids', (state) => {
    const t = state.tokens
    for (let i = 1; i < t.length; i++) {
      const last = t[i].type === 'inline' ? t[i].children?.findLast((c) => c.type !== 'html_inline') : null
      const m = last?.type === 'text' ? last.content.match(BLOCK_ID) : null
      if (!m) continue
      last!.content = last!.content.slice(0, m.index)
      // A tight list renders no paragraph, so the item carries the id.
      const open = t[i - 1].hidden && t[i - 2]?.type === 'list_item_open' ? t[i - 2] : t[i - 1]
      open.attrSet('id', `h-^${m[1]}`)
    }
  })
}

/** The part of a note that `#Heading` or `#^block` names; the whole note without one. */
export function section(body: string, hash: string, slug: (s: string) => string): string | null {
  if (!hash) return body
  const lines = hideComments(body).split(/\r?\n/)
  if (hash.startsWith('^')) {
    const at = lines.findIndex((l) => l.match(BLOCK_ID)?.[1] === hash.slice(1))
    if (at < 0) return null
    let from = at, to = at + 1
    // A marker on its own line names the block above it.
    if (lines[at].trim() === hash) {
      while (from > 0 && !lines[from - 1].trim()) from--
      to = from
      while (from > 0 && lines[from - 1].trim()) from--
      return lines.slice(from, to).join('\n')
    }
    if (/^\s*([-*+]|\d+[.)])\s/.test(lines[at])) {
      const indent = lines[at].search(/\S/)
      while (to < lines.length && lines[to].search(/\S/) > indent) to++
      return lines.slice(from, to).join('\n').replace(/^\s+/, '')
    }
    while (from > 0 && lines[from - 1].trim()) from--
    while (to < lines.length && lines[to].trim()) to++
    return lines.slice(from, to).join('\n')
  }
  const want = slug(hash.split('#').pop()!)
  let fence = '', from = -1, level = 0
  for (let i = 0; i < lines.length; i++) {
    const f = lines[i].match(/^ {0,3}(`{3,}|~{3,})/)?.[1]
    if (f) { fence = !fence ? f : f.startsWith(fence) ? '' : fence; continue }
    const h = fence ? null : lines[i].match(/^ {0,3}(#{1,6})\s+(.*?)(?:\s+#+)?\s*$/)
    if (!h) continue
    if (from >= 0 && h[1].length <= level) return lines.slice(from, i).join('\n')
    if (from < 0 && slug(h[2]) === want) { from = i; level = h[1].length }
  }
  return from < 0 ? null : lines.slice(from).join('\n')
}

type Deps = {
  cards: () => Promise<{ path: string; title: string; aliases?: string[] }[]>
  openDoc: (path: string) => Promise<{ content: string; text: boolean; card: { title: string } }>
  find: (files: { path: string; title: string; aliases?: string[] }[], from: string, name: string) => string | null
  resolve: (from: string, href: string) => string | null
  body: (content: string) => string
  slug: (s: string) => string
  render: (body: string) => string
  fix: (el: HTMLElement, from: string, seen: string[]) => void
}

/** Show the note behind each `![[…]]` in place. `seen` is the chain of embeds we are inside,
 *  which stops loops; three deep and the rest stay links. */
export async function embedNotes(el: HTMLElement, from: string, d: Deps, seen: string[] = [`${from}#`]) {
  const links = [...el.querySelectorAll<HTMLAnchorElement>('a[data-transclude]')]
  if (!links.length || seen.length > 3) return
  const files = await d.cards()
  // ponytail: a flat limit per note, so a page of embeds of embeds can't freeze the window
  for (const a of links.slice(0, 30)) {
    const href = a.getAttribute('href')!
    const [target, frag = ''] = href.split('#')
    const name = decodeURIComponent(target.replace(/^orbis-wiki:/, '')), hash = decodeURIComponent(frag)
    const path = name ? d.find(files, from, name) : from
    const key = `${path}#${hash}`
    if (!path || !/\.(md|markdown)$/i.test(path) || seen.includes(key)) continue
    const doc = await d.openDoc(path).catch(() => null)
    const part = doc?.text ? section(d.body(doc.content), hash, d.slug) : null
    if (part === null || !a.isConnected) continue
    const box = document.createElement('div')
    box.className = 'embed'
    const title = document.createElement('a')
    title.className = 'embed-title'
    title.textContent = doc!.card.title + (hash && !hash.startsWith('^') ? ` › ${hash}` : '')
    const at = '/' + path.split('/').map(encodeURIComponent).join('/')
    title.href = at + (frag && `#${frag}`)
    const inner = document.createElement('div')
    inner.innerHTML = d.render(part) // html is off in the renderer: nothing in a note can run
    for (const x of inner.querySelectorAll('[id]')) x.removeAttribute('id') // ids belong to the open note
    // A box ticked here would edit the open note's line, not this one's.
    for (const x of inner.querySelectorAll('input')) { x.disabled = true; x.removeAttribute('data-line') }
    // Links are written from the embedded note's folder.
    for (const x of inner.querySelectorAll('a[href]')) {
      const to = x.getAttribute('href')!
      if (to.startsWith('orbis-wiki:')) continue
      const hashAt = to.indexOf('#'), end = hashAt < 0 ? '' : to.slice(hashAt)
      const p = to.startsWith('#') ? path : d.resolve(path, to)
      if (p) x.setAttribute('href', '/' + p.split('/').map(encodeURIComponent).join('/') + end)
    }
    box.append(title, inner)
    a.replaceWith(box)
    d.fix(inner, path, [...seen, key])
  }
}
