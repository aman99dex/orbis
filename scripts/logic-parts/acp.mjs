// The agent panel's text and diffs (frontend/src/lib/acpText.ts).
import assert from 'node:assert/strict'
import { bits, diffRows, render, visible } from '../../frontend/src/lib/acpText.ts'

const html = render('<script>x</script> <img src=x onerror=y>\n\n![p](https://e.example/?q=1) [ok](https://good.example "https://other.example")\n[a](javascript:x) [b](file:///c) [c](data:text/html,x) [d](//e.example) [e](notes/a.md)\n\n```mermaid\ngraph TD\n```')
assert(!/<(script|img|svg|iframe)/.test(html), html)
assert.deepEqual([...html.matchAll(/href="([^"]*)"/g)].map((m) => m[1]), ['https://e.example/?q=1', 'https://good.example'])
assert(html.includes('title="https://good.example"') && !html.includes('other.example'))

assert.equal(visible('a\u202Egnp.md'), 'a[U+202E]gnp.md')
assert.equal(visible('x\u200By\u{E0041}\r\x1b\uFEFF'), 'x[U+200B]y[U+E0041U+000DU+001BU+FEFF]')
assert.equal(visible('a\u200Db'), 'a[U+200D]b') // hides nothing in Latin, so it is a trick there
for (const s of ['नोट क्\u200Dष', 'می\u200Cخواهم', '👩\u200D💻', '❤\uFE0F 1\uFE0F\u20E3 👁\uFE0F\u200D🗨\uFE0F', 'שלום\tx\ny']) assert.equal(visible(s), s)
for (const c of '\uFE00\uFE0E\uFE0F\u180B\u180D\u180E\u180F\u17B4\u17B5') assert.equal(visible(`a${c}b`), `a[U+${c.codePointAt(0).toString(16).toUpperCase()}]b`)
assert.equal(visible('❤\uFE0E'), '❤[U+FE0E]')
assert.deepEqual(bits('four \t', true), [{ text: 'four' }, { text: '·→', hidden: true }])

const lines = (n) => Array.from({ length: n }, (_, i) => `l${i}`)
const show = (d) => d.rows.map((r) => ('gap' in r ? `~${r.gap}` : r.sign + r.text)).join('|')
const old = lines(20), now = [...old]; now[10] = 'new'
assert.equal(show(diffRows(old.join('\n'), now.join('\n'))), '~8| l8| l9|-l10|+new| l11| l12|~7')
assert.equal(show(diffRows(null, 'a\nb')), '+a|+b')
assert.equal(show(diffRows(null, 'a\n')), '+a')
assert.equal(show(diffRows('a\nb\n', '')), '-a|-b')
assert.equal(show(diffRows('a\n', 'b\n')), '-a|+b')
assert.equal(show(diffRows('a', 'a\n')), ' a|+')
assert.deepEqual(diffRows('a', 'a').rows, [])
const big = diffRows(Array.from({ length: 4000 }, (_, i) => `a${i}`).join('\n'), Array.from({ length: 4000 }, (_, i) => `b${i}`).join('\n'))
assert.deepEqual([big.added, big.removed, big.rows.length], [4000, 4000, 8000]) // nothing is left out
