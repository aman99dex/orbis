// Slides on screen and everything that leaves the app: PDF through the print dialog, and HTML.
import * as api from './api'
import { enhance, fixRefs, render, stripFrontmatter } from './md'
import { splitSlides } from './changes'
import { parseSlide, stripSlideComments, themeOf, type Slide } from './deck'
import './slides.css'

export type Page = { html: string; notes: string; steps: number; layout: Slide['layout'] }

function page(source: string): Page {
  const s = parseSlide(source)
  const cols: string[] = []
  for (const x of s.segments) {
    const html = render(x.md)
    cols[x.col] = (cols[x.col] ?? '') + (x.step ? `<div class="step">${html}</div>` : html)
  }
  const body = cols.length > 1 ? `<div class="cols">${Array.from(cols, (c) => `<div class="col">${c ?? ''}</div>`).join('')}</div>` : (cols[0] ?? '')
  const t = document.createElement('template')
  t.innerHTML = (s.head ? render(s.head) : '') + body
  // `+` list items carry an invisible mark (see parseSlide).
  const walk = document.createTreeWalker(t.content, NodeFilter.SHOW_TEXT)
  for (let n; (n = walk.nextNode() as Text | null); ) {
    if (!n.data.includes('\u2063')) continue
    n.data = n.data.replace(/ ?\u2063/g, '')
    n.parentElement?.closest('li')?.classList.add('step')
  }
  return { html: t.innerHTML, notes: s.notes && render(s.notes), layout: s.layout, steps: t.content.querySelectorAll('.step').length }
}

export const pages = (content: string): Page[] => splitSlides(stripFrontmatter(content)).map(page)

/** A slide taller than its screen shrinks a little first, and scrolls past that. */
export function fit(stage: HTMLElement, slide: HTMLElement) {
  slide.style.zoom = '1'
  for (let z = 0.95; z >= 0.7 && stage.scrollHeight > stage.clientHeight + 1; z -= 0.05) slide.style.zoom = String(z)
}

/** fixRefs, then wait for what it does later: maths and diagrams are drawn, embeds looked up, images load. */
async function filled(el: HTMLElement, from: string) {
  fixRefs(el, from)
  await enhance(el)
  for (let i = 0; i < 30 && el.querySelector('img[data-embed]:not([src])'); i++) await new Promise((r) => setTimeout(r, 50))
  const images = [...el.querySelectorAll('img[src]')] as HTMLImageElement[]
  await Promise.race([Promise.all(images.map((i) => i.decode().catch(() => {}))), new Promise((r) => setTimeout(r, 4000))])
}

async function dataURL(url: string): Promise<string> {
  const res = await fetch(url)
  if (!res.ok) throw new Error(`${res.status}`)
  const blob = await res.blob()
  return new Promise((done) => { const r = new FileReader(); r.onload = () => done(r.result as string); r.readAsDataURL(blob) })
}

/** Images become part of the document; one that can't be read stays as it was. */
async function inline(el: HTMLElement) {
  for (const img of el.querySelectorAll('img[src]:not([src^="data:"])') as NodeListOf<HTMLImageElement>) {
    try { img.src = await dataURL(img.src) } catch {}
  }
}

/** Pages whose images need no vault, for the presenter window. */
export async function portable(deck: Page[], from: string): Promise<Page[]> {
  const out: Page[] = []
  for (const p of deck) {
    const el = document.createElement('div')
    el.innerHTML = p.html
    await filled(el, from)
    await inline(el)
    out.push({ ...p, html: el.innerHTML })
  }
  return out
}

const escape = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
const noteHTML = (content: string) => render(stripSlideComments(stripFrontmatter(content)))

/** A hidden copy of the note (or its slides), printed alone: see `@media print` in slides.css. */
export async function print(doc: api.Doc, slides: boolean) {
  document.getElementById('print')?.remove()
  const box = document.createElement('div')
  box.id = 'print'
  if (slides) {
    const theme = themeOf(doc.content) || 'light'
    box.innerHTML = '<style>@page { size: 1280px 720px; margin: 0 }</style>' + pages(doc.content)
      .map((p) => `<section class="slide-frame" data-deck="${theme}"><div class="slide prose layout-${p.layout}">${p.html}</div></section>`).join('')
  } else box.innerHTML = `<style>@page { size: A4; margin: 18mm 16mm }</style><article class="prose">${noteHTML(doc.content)}</article>`
  // Light before anything is drawn, so diagrams come out light too.
  const root = document.documentElement, theme = root.dataset.theme, title = document.title
  root.dataset.theme = 'light'
  document.body.append(box)
  await filled(box, doc.card.path)
  await document.fonts.ready
  for (const frame of box.querySelectorAll<HTMLElement>('.slide-frame')) fit(frame, frame.querySelector<HTMLElement>('.slide')!)

  document.title = doc.card.title // the dialog offers this as the file name
  // On a Mac the print sheet doesn't report back; the first touch after it does.
  const over = ['afterprint', 'pointerdown', 'keydown']
  const done = () => {
    for (const e of over) window.removeEventListener(e, done, true)
    box.remove()
    document.title = title
    if (theme) root.dataset.theme = theme
    else delete root.dataset.theme
  }
  for (const e of over) window.addEventListener(e, done, true)
  window.print()
}

/** The app's stylesheets with their fonts inside, so the page looks right anywhere. */
async function styles(): Promise<string> {
  let css = ''
  for (const sheet of document.styleSheets) {
    for (const rule of sheet.cssRules) {
      let text = rule.cssText
      if (rule instanceof CSSFontFaceRule) {
        for (const [whole, url] of [...text.matchAll(/url\("([^"]+)"\)/g)]) {
          try { text = text.replace(whole, `url("${await dataURL(new URL(url, sheet.href ?? location.href).href)}")`) } catch {}
        }
      }
      css += text + '\n'
    }
  }
  return css
}

/** One self-contained file. Its policy lets nothing in it run or load. */
export async function toHTML(doc: api.Doc): Promise<string> {
  const el = document.createElement('article')
  el.className = 'prose'
  el.innerHTML = noteHTML(doc.content)
  const holder = document.createElement('div')
  holder.id = 'print' // off screen, but laid out
  holder.append(el)
  document.getElementById('print')?.remove()
  document.body.append(holder)
  try {
    await filled(el, doc.card.path)
    await inline(el)
    for (const b of el.querySelectorAll('.copy')) b.remove()
    for (const box of el.querySelectorAll('input')) box.setAttribute('disabled', '')
    for (const a of el.querySelectorAll('a')) if (!/^(https?:|mailto:|#)/i.test(a.getAttribute('href') ?? '')) a.removeAttribute('href')
    return `<!doctype html>
<html lang="en" data-theme="light">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escape(doc.card.title)}</title>
<style>
${await styles()}
html, body { height: auto; overflow: auto; background: var(--sheet); }
</style>
</head>
<body>
${el.outerHTML}
</body>
</html>
`
  } finally { holder.remove() }
}

/** What the "Export as" commands do; the returned text is for the notice bar. */
export async function exportDoc(doc: api.Doc, kind: 'pdf' | 'slides' | 'html'): Promise<string> {
  if (kind !== 'html') { await print(doc, kind === 'slides'); return '' }
  const name = doc.card.path.split('/').pop()!.replace(/\.\w+$/, '') + '.html'
  const saved = await api.exportHtml(name, await toHTML(doc))
  return saved ? `Exported to ${saved}` : ''
}
