// The second pass over rendered Markdown: code colours, maths and diagrams. Each library
// is loaded only when a note needs it, and the source stays in the page for Copy.
import { classHighlighter, highlightCode } from '@lezer/highlight'

const runs = new WeakMap<Element, Promise<void>>()
const once = (e: Element, job: () => Promise<void>) => runs.get(e) ?? (runs.set(e, job().catch(() => {})), runs.get(e)!)

/** Call after inserting `render()` output; safe to call again on the same element. */
export function enhance(el: HTMLElement): Promise<void> {
  const jobs: Promise<void>[] = []
  for (const m of el.querySelectorAll<HTMLElement>('.math')) jobs.push(once(m, () => maths(m)))
  for (const c of el.querySelectorAll<HTMLElement>('pre > code[class^="language-"]')) {
    const lang = c.className.slice(9).split(/\s/)[0]
    jobs.push(once(c, () => (lang === 'mermaid' ? diagram(c) : colour(c, lang))))
  }
  return Promise.all(jobs).then(() => {})
}

export async function maths(el: HTMLElement) {
  const [{ default: katex }] = await Promise.all([import('katex'), import('katex/dist/katex.min.css')])
  const tex = el.textContent ?? ''
  el.title = tex
  katex.render(tex, el, { displayMode: el.classList.contains('block'), throwOnError: false, trust: false, maxSize: 40, maxExpand: 200 })
}

async function colour(code: HTMLElement, lang: string) {
  const text = code.textContent ?? ''
  if (text.length > 50_000) return
  const [{ LanguageDescription }, { languages }] = await Promise.all([import('@codemirror/language'), import('@codemirror/language-data')])
  const desc = LanguageDescription.matchLanguageName(languages, lang)
  if (!desc) return
  const { language } = await desc.load()
  const out = document.createDocumentFragment()
  highlightCode(text, language.parser.parse(text), classHighlighter,
    (s, cls) => out.append(cls ? Object.assign(document.createElement('span'), { className: cls, textContent: s }) : s),
    () => out.append('\n'))
  code.replaceChildren(out)
}

// The page's own colours, so a diagram looks at home in every theme.
function look(box: HTMLElement) {
  const css = getComputedStyle(box), v = (name: string) => css.getPropertyValue(name).trim()
  const [ink, soft, sheet, line] = [v('--ink'), v('--sheet-2'), v('--sheet'), v('--ink-2')]
  return { background: sheet, primaryColor: soft, primaryTextColor: ink, primaryBorderColor: v('--chrome-2'), secondaryColor: sheet, tertiaryColor: sheet, lineColor: line, textColor: ink, fontSize: '15px' }
}

let drawn = 0, queue: Promise<unknown> = Promise.resolve()

// mermaid keeps global state, so diagrams are drawn one at a time.
export function draw(box: HTMLElement, source: string) {
  const job = queue.then(async () => {
    const [{ default: mermaid }, { default: purify }] = await Promise.all([import('mermaid'), import('dompurify')])
    mermaid.initialize({ startOnLoad: false, securityLevel: 'strict', theme: 'base', themeVariables: look(box), htmlLabels: false, fontFamily: getComputedStyle(box).fontFamily,
      secure: ['secure', 'securityLevel', 'startOnLoad', 'maxTextSize', 'themeCSS', 'fontFamily', 'htmlLabels'] } as Parameters<typeof mermaid.initialize>[0])
    const id = `mermaid-${++drawn}`
    try {
      const { svg } = await mermaid.render(id, source)
      // The note may be an agent's: the SVG is cleaned again before it goes in.
      box.innerHTML = purify.sanitize(svg, { USE_PROFILES: { svg: true, svgFilters: true } })
      box.classList.remove('failed')
    } catch (e) {
      document.getElementById(`d${id}`)?.remove()
      box.textContent = `This diagram has an error: ${e instanceof Error ? e.message : e}`
      box.classList.add('failed')
    }
  })
  queue = job.catch(() => {})
  return job
}

export { watch }

async function diagram(code: HTMLElement) {
  const pre = code.parentElement!, source = code.textContent ?? ''
  watch()
  const box = document.createElement('div')
  box.className = 'diagram'
  box.dataset.source = source
  pre.parentElement!.prepend(box) // Copy still reads the element after it: the source
  await draw(box, source)
  pre.hidden = !box.classList.contains('failed') // a broken diagram shows its source
}

let watching = false
function watch() {
  if (watching) return
  watching = true
  const redraw = () => { for (const b of document.querySelectorAll<HTMLElement>('.diagram')) draw(b, b.dataset.source!) }
  new MutationObserver(redraw).observe(document.documentElement, { attributeFilter: ['data-theme'] })
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', redraw)
}
