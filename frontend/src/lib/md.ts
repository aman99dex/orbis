import MarkdownIt from 'markdown-it'
import { drawEmbeds } from './drawEmbed'
import { cards, openDoc, vaultURL } from './api'
import { embedNotes, obsidian } from './obsidian'
import { anchors, findFile, markBlocks, resolvePath, splitSlides, slug, stripFrontmatter, tasks, wikilinks, type Block, type Hunk } from './changes'
import { extras } from './mdext'
import { enhance } from './enhance'

export { resolvePath, stripFrontmatter, enhance }

// html:false — agent-written Markdown must never run script in the app window.
const md = new MarkdownIt({ html: false, linkify: true, typographer: true }).use(tasks).use(anchors).use(wikilinks).use(extras).use(obsidian)

// Wide tables and code scroll inside themselves; code gets a copy button.
md.renderer.rules.table_open = () => '<div class="table"><table>'
md.renderer.rules.table_close = () => '</table></div>'
for (const name of ['fence', 'code_block']) {
  const plain = md.renderer.rules[name]!
  md.renderer.rules[name] = (...args) => `<div class="code"><button class="copy" type="button">Copy</button>${plain(...args)}</div>`
}

md.validateLink = (url) => !/^(javascript|vbscript|file):/i.test(url.trim())

/** With `lines`, blocks carry the source line they start on (`data-src`), for scrolling along. */
export function render(body: string, lines = false): string {
  if (!lines) return md.render(body)
  const env = {}
  const tokens = md.parse(body, env)
  for (const t of tokens) if (t.map && t.nesting >= 0 && t.type !== 'inline') t.attrSet('data-src', String(t.map[0]))
  return md.renderer.render(tokens, md.options, env)
}

export type Heading = { level: number; text: string; line: number; id: string }

export function headings(body: string): Heading[] {
  const t = md.parse(body, {})
  return t.flatMap((h, i) => h.type !== 'heading_open' ? [] : [{
    level: Number(h.tag[1]), line: h.map![0], id: String(h.attrGet('id')),
    text: (t[i + 1].children ?? []).filter((c) => c.type === 'text' || c.type === 'code_inline').map((c) => c.content).join(''),
  }])
}

export type Part = { edited: boolean; items: { removed: string; html: string }[] }

/** The body as top-level blocks, with the ones `hunks` touched grouped into edited parts. */
export function renderMarked(body: string, hunks: Hunk[]): { parts: Part[]; tail: string } {
  const env = {}
  const tokens = md.parse(body, env)
  const groups: (typeof tokens)[] = []
  let depth = 0
  for (const t of tokens) {
    if (!depth) groups.push([])
    groups[groups.length - 1].push(t)
    depth += t.nesting
  }
  const ranges = groups.map((g): [number, number] => g[0].map ?? [0, 0])
  const { blocks, tail } = markBlocks(ranges, hunks, body.split(/\r?\n/))
  const parts: Part[] = []
  groups.forEach((g, i) => {
    const b: Block = blocks[i]
    let part = parts[parts.length - 1]
    if (!part || part.edited !== b.changed) parts.push((part = { edited: b.changed, items: [] }))
    part.items.push({ removed: b.removed, html: md.renderer.render(g, md.options, env) })
  })
  return { parts, tail }
}

/** One rendered page per slide; see splitSlides. */
export function slides(body: string): string[] {
  return splitSlides(stripFrontmatter(body)).map((s) => render(s))
}

/** Point relative and `![[embedded]]` images inside `el` at the vault and mark wikilinks. */
export function fixRefs(el: HTMLElement, from: string, seen?: string[]) {
  drawEmbeds(el, from)
  enhance(el)
  embedNotes(el, from, { cards, openDoc, find: findFile, resolve: resolvePath, body: stripFrontmatter, slug, render, fix: fixRefs }, seen)
  const embeds = [...el.querySelectorAll<HTMLImageElement>('img[data-embed]')]
  for (const img of el.querySelectorAll<HTMLImageElement>('img:not([data-embed])')) {
    const p = resolvePath(from, img.getAttribute('src') || '')
    if (p) img.src = vaultURL(p)
  }
  if (embeds.length) cards().then((files) => {
    for (const img of embeds) {
      const p = findFile(files, from, img.dataset.embed!)
      if (p) img.src = vaultURL(p)
    }
  })
  for (const a of el.querySelectorAll('a')) {
    if (a.getAttribute('href')?.startsWith('orbis-wiki:')) a.classList.add('wiki')
  }
}
