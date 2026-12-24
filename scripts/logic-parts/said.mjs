// What language servers say (frontend/src/lib/said.ts).
import assert from 'node:assert/strict'
import { marked } from 'marked'
import { fit, readable, visible } from '../../frontend/src/lib/said.ts'

// No text may hold the page up, whatever is repeated in it.
const signs = ['[a](', '![a](', '[', '*a ', '**a', '_a ', '*a_', '~~a ', '`a', '`` ` ', '<a ', '>', '1. ', '- a\n ', '|a', '[a]: ', '[a][', '\\', '[a](\n']
for (const sign of signs) for (const text of [sign.repeat(20000), (sign.repeat(49) + '\n\n').repeat(400), (sign.repeat(49) + '\n \t\r\n').repeat(400), (sign.repeat(199) + '\n\n').repeat(99)]) {
  const at = performance.now(), r = readable(text)
  assert.ok(r.text.length <= 20001)
  if (r.markdown) try { marked.parse(r.text, { async: false }) } catch { /* too deep: shown as plain text */ }
  const took = performance.now() - at
  assert.ok(took < 1500, `${JSON.stringify(sign)} took ${Math.round(took)} ms`)
}
assert.equal(readable('[a]('.repeat(2000)).markdown, false)
// Ordinary documentation keeps its looks, long lists of links too.
assert.equal(readable('Adds **one**. See [`Vec`](https://a.b/c).\n\n'.repeat(300)).markdown, true)

assert.equal(visible('a\nb\t c'), 'a b c')
assert.equal(visible('/lib/\u202etxt.sr\u2066\u200b\u0007'), '/lib/\ufffdtxt.sr\ufffd\ufffd\ufffd')
assert.equal(visible('क्‍ष नोट é'), 'क्‍ष नोट é')

const lines = ['fn a() {', '', '}'], doc = { lines: 3, line: (n) => { assert.ok(n >= 1 && n <= 3); return lines[n - 1] } }
const p = (line, character) => ({ line, character })
assert.deepEqual(fit(doc, { start: p(0, 3), end: p(0, 4) }), { start: p(0, 3), end: p(0, 4) })
assert.deepEqual(fit(doc, { start: p(0, 3), end: p(0, 99) }), { start: p(0, 3), end: p(0, 8) })
assert.deepEqual(fit(doc, { start: p(9, 0), end: p(9, 5) }), { start: p(2, 1), end: p(2, 1) })
assert.deepEqual(fit(doc, { start: p(-1, -4), end: p(NaN, 1.5) }), { start: p(0, 0), end: p(0, 1) })
assert.deepEqual(fit(doc, { start: p(2, 1), end: p(0, 0) }), { start: p(2, 1), end: p(2, 1) })
assert.deepEqual(fit(doc, undefined), { start: p(0, 0), end: p(0, 0) })
