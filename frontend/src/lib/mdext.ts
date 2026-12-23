// Markdown beyond CommonMark: maths, ==highlight==, callouts and footnotes.
// Only marks things up; enhance.ts draws maths and diagrams once the HTML is on screen.
import type MarkdownIt from 'markdown-it'

export function extras(md: InstanceType<typeof MarkdownIt>) {
  const esc = md.utils.escapeHtml

  // $x$ and $$x$$. "$5 and $10" is money: a closing $ may not follow a space or precede a digit.
  md.inline.ruler.after('escape', 'math', (state, silent) => {
    const s = state.src, at = state.pos
    if (s[at] !== '$') return false
    const d = s[at + 1] === '$' ? '$$' : '$'
    let end = at + d.length
    if (d === '$' && /\s|^$/.test(s[end] ?? '')) return false
    for (; (end = s.indexOf(d, end)) >= 0 && end < state.posMax; end += d.length) if (s[end - 1] !== '\\') break
    if (end < 0 || end >= state.posMax) return false
    const tex = s.slice(at + d.length, end)
    if (!tex.trim() || (d === '$' && (/\s$/.test(tex) || /\d/.test(s[end + 1] ?? '')))) return false
    if (!silent) state.push('math_inline', 'span', 0).content = tex
    state.pos = end + d.length
    return true
  })
  md.renderer.rules.math_inline = (t, i) => `<span class="math">${esc(t[i].content)}</span>`

  md.block.ruler.before('fence', 'math_block', (state, start, endLine, silent) => {
    const line = (n: number) => state.src.slice(state.bMarks[n] + state.tShift[n], state.eMarks[n]).trimEnd()
    if (state.sCount[start] - state.blkIndent >= 4 || !line(start).startsWith('$$')) return false
    let n = start, first = line(start).slice(2)
    const body: string[] = []
    if (first.endsWith('$$') && first.length >= 2) body.push(first.slice(0, -2))
    else {
      if (first.includes('$$')) return false // text after it: inline maths
      body.push(first)
      for (n++; n < endLine && !line(n).endsWith('$$'); n++) body.push(line(n))
      if (n >= endLine) return false // unclosed: leave it as text
      body.push(line(n).slice(0, -2))
    }
    if (silent) return true
    const t = state.push('math_block', 'div', 0)
    t.content = body.join('\n').trim()
    t.map = [start, n + 1]
    state.line = n + 1
    return true
  }, { alt: ['paragraph'] })
  md.renderer.rules.math_block = (t, i) => `<div class="math block"${md.renderer.renderAttrs(t[i])}>${esc(t[i].content)}</div>\n`

  md.inline.ruler.before('emphasis', 'mark', (state, silent) => {
    const s = state.src, at = state.pos
    if (silent || s[at] !== '=' || s[at + 1] !== '=') return false
    const m = /^==(?![\s=])((?:[^\n=]|=(?!=))*?[^\s=])==/.exec(s.slice(at, state.posMax))
    if (!m) return false
    const max = state.posMax
    state.push('mark_open', 'mark', 1)
    state.pos = at + 2
    state.posMax = at + m[0].length - 2
    state.md.inline.tokenize(state)
    state.push('mark_close', 'mark', -1)
    state.pos = at + m[0].length
    state.posMax = max
    return true
  })

  // > [!note] Title
  md.core.ruler.before('inline', 'callouts', (state) => {
    const t = state.tokens
    for (let i = 0; i + 2 < t.length; i++) {
      if (t[i].type !== 'blockquote_open' || t[i + 1].type !== 'paragraph_open' || t[i + 2].type !== 'inline') continue
      const m = /^\[!([A-Za-z-]+)\][+-]?[ \t]*([^\n]*)(?:\n|$)/.exec(t[i + 2].content)
      if (!m) continue
      const kind = m[1].toLowerCase()
      t[i].attrJoin('class', `callout callout-${kind}`)
      t[i + 2].content = t[i + 2].content.slice(m[0].length)
      const title = new state.Token('html_block', '', 0)
      title.content = `<p class="callout-title">${esc(m[2] || kind[0].toUpperCase() + kind.slice(1))}</p>`
      t.splice(i + 1, t[i + 2].content ? 0 : 3, title)
    }
  })

  // [^id] and "[^id]: text". The note stays where it is written; the two link to each other.
  const id = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}_-]/gu, '-')
  md.block.ruler.before('reference', 'footnote_def', (state, start, _end, silent) => {
    const from = state.bMarks[start] + state.tShift[start]
    const m = /^\[\^([^\]\s]+)\]:[ \t]*(.*)/.exec(state.src.slice(from, state.eMarks[start]))
    if (!m || state.sCount[start] - state.blkIndent >= 4) return false
    if (silent) return true
    const open = state.push('footnote_open', 'div', 1)
    open.attrSet('class', 'footnote')
    open.attrSet('id', `h-fn-${id(m[1])}`)
    open.map = [start, start + 1]
    const text = state.push('inline', '', 0)
    text.content = m[2]
    text.children = []
    const close = state.push('footnote_close', 'div', -1)
    close.meta = { id: id(m[1]), label: m[1] }
    state.line = start + 1
    return true
  }, { alt: ['paragraph'] })
  md.renderer.rules.footnote_close = (t, i) => ` <a href="#fnref-${t[i].meta!.id}" aria-label="Back to the text">↩</a></div>\n`
  // Label the definition with its number.
  md.core.ruler.push('footnote_labels', (state) => {
    state.tokens.forEach((t, i) => {
      if (t.type !== 'footnote_open') return
      const label = state.tokens[i + 2].meta!.label
      const pre = new state.Token('text', '', 0)
      pre.content = `${label}. `
      state.tokens[i + 1].children!.unshift(pre)
    })
  })
  md.renderer.rules.footnote_open = (t, i, _o, _e, self) => `<div${self.renderAttrs(t[i])}>`
  md.inline.ruler.before('link', 'footnote_ref', (state, silent) => {
    const m = /^\[\^([^\]\s]+)\]/.exec(state.src.slice(state.pos, state.posMax))
    if (!m) return false
    if (!silent) state.push('footnote_ref', 'sup', 0).meta = { id: id(m[1]), label: m[1] }
    state.pos += m[0].length
    return true
  })
  md.renderer.rules.footnote_ref = (t, i) => {
    const { id: n, label } = t[i].meta as { id: string; label: string }
    return `<sup class="fnref" id="h-fnref-${n}"><a href="#fn-${n}">${esc(label)}</a></sup>`
  }
}
