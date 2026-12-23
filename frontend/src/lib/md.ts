import MarkdownIt from 'markdown-it'
import { cards, openDoc, vaultURL } from './api'
import { embedNotes, obsidian } from './obsidian'
import { anchors, findFile, markBlocks, resolvePath, splitSlides, slug, stripFrontmatter, tasks, wikilinks, type Block, type Hunk } from './changes'

export { resolvePath, stripFrontmatter }

// html:false — agent-written Markdown must never run script in the app window.
const md = new MarkdownIt({ html: false, linkify: true, typographer: true }).use(tasks).use(anchors).use(wikilinks).use(obsidian)

// Wide tables and code scroll inside themselves; code gets a copy button.
md.renderer.rules.table_open = () => '<div class="table"><table>'
md.renderer.rules.table_close = () => '</table></div>'
for (const name of ['fence', 'code_block']) {
  const plain = md.renderer.rules[name]!
  md.renderer.rules[name] = (...args) => `<div class="code"><button class="copy" type="button">Copy</button>${plain(...args)}</div>`
}

md.validateLink = (url) => !/^(javascript|vbscript|file):/i.test(url.trim())

export function render(body: string): string {
  return md.render(body)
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
  return splitSlides(stripFrontmatter(body)).map(render)
}

/** Point relative and `![[embedded]]` images inside `el` at the vault and mark wikilinks. */
export function fixRefs(el: HTMLElement, from: string, seen?: string[]) {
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
