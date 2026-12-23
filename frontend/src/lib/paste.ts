// Rich text copied from a web page, as clean Markdown. Loaded on the first such paste.
import TurndownService from 'turndown'

const web = (url: string) => /^(https?|mailto):/i.test(url)

const td = new TurndownService({ headingStyle: 'atx', hr: '---', bulletListMarker: '-', codeBlockStyle: 'fenced', emDelimiter: '*' })
td.remove(['script', 'style', 'noscript', 'iframe', 'object', 'template', 'button', 'select', 'textarea', 'title'])
td.addRule('link', {
  filter: 'a',
  replacement: (text, node) => {
    const href = (node as Element).getAttribute('href') ?? ''
    return web(href) && text.trim() ? `[${text.trim()}](${href.replace(/\(/g, '%28').replace(/\)/g, '%29').replace(/ /g, '%20')})` : text
  },
})
td.addRule('image', {
  filter: 'img',
  replacement: (_, node) => {
    const el = node as HTMLElement, src = el.getAttribute('src') ?? ''
    // One-pixel and hidden pictures are there to track who reads.
    const tiny = ['width', 'height'].some((a) => /^[01](px)?$/.test(el.getAttribute(a) ?? ''))
    if (!/^https?:/i.test(src) || tiny || /display:\s*none|visibility:\s*hidden/i.test(el.getAttribute('style') ?? '')) return ''
    return `![${(el.getAttribute('alt') ?? '').replace(/[[\]\n]/g, ' ')}](${src.replace(/\(/g, '%28').replace(/\)/g, '%29').replace(/ /g, '%20')})`
  },
})
td.addRule('item', {
  filter: 'li',
  replacement: (content, node) => {
    const list = node.parentNode as HTMLOListElement
    const mark = list.nodeName === 'OL' ? `${(list.start || 1) + Array.prototype.indexOf.call(list.children, node)}. ` : '- '
    const box = (node as Element).querySelector(':scope > input[type=checkbox], :scope > p > input[type=checkbox]') as HTMLInputElement | null
    const text = content.replace(/^\n+|\n+$/g, '').replace(/\n/g, '\n' + ' '.repeat(mark.length))
    return mark + (box ? `[${box.hasAttribute('checked') ? 'x' : ' '}] ` : '') + text.trimStart() + (node.nextSibling ? '\n' : '')
  },
})
td.addRule('strike', { filter: ['del', 's'], replacement: (text) => (text.trim() ? `~~${text}~~` : text) })
// Google Docs wraps everything in a <b> that isn't bold.
td.addRule('notBold', { filter: (n) => n.nodeName === 'B' && /font-weight:\s*normal/i.test(n.getAttribute('style') ?? ''), replacement: (text) => text })
td.addRule('table', {
  filter: 'table',
  replacement: (content, node) => {
    const table = node as HTMLTableElement
    // Tables that only lay a page out are read straight through. First, because `content` is
    // already converted: doing the cells again at every level doubles the work each time.
    if (table.querySelector('table')) return `\n\n${content.trim()}\n\n`
    const rows = [...table.rows].map((r) => [...r.cells].map((c) => td.turndown(c.innerHTML).replace(/\s*\n\s*/g, ' ').replace(/\|/g, '\\|')))
    const width = Math.max(0, ...rows.map((r) => r.length))
    if (width < 2) return `\n\n${content.trim()}\n\n`
    const line = (cells: string[]) => `| ${Array.from({ length: width }, (_, i) => cells[i] ?? '').join(' | ')} |`
    return `\n\n${[line(rows[0]), line(Array(width).fill('---')), ...rows.slice(1).map(line)].join('\n')}\n\n`
  },
})

export const toMarkdown = (html: string) => td.turndown(html).replace(/\u00a0/g, ' ').replace(/\n{3,}/g, '\n\n').trim()
