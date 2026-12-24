// The remembered layout, the divider's limits and which file comes back (frontend/src/lib/split.ts).
import assert from 'node:assert/strict'
import { companion, limit, restore } from '../../frontend/src/lib/split.ts'

const have = new Set(['a.md', 'b.md'])
const back = (o) => restore(typeof o === 'string' ? o : JSON.stringify(o), have)
const none = { tabs: [], active: null, other: null, share: 0.5, aside: false, terminal: false }
for (const bad of ['', '{', 'null', '[]', '3', '{"tabs":5,"other":7,"share":"x"}', '{"share":1e999}']) assert.deepEqual(back(bad), none, bad)
assert.deepEqual(back({ tabs: ['a.md', 'gone.md', 4], active: 'a.md' }), { ...none, tabs: ['a.md'], active: 'a.md' }) // as older versions wrote it
assert.deepEqual(back({ active: 'a.md', other: { path: 'b.md', left: true }, share: 0.3 }), { ...none, active: 'a.md', other: { path: 'b.md', left: true }, share: 0.3 })
assert.deepEqual(back({ active: 'a.md', other: { path: 'gone.md', left: true } }), { ...none, active: 'a.md' })
assert.deepEqual(back({ active: 'gone.md', other: { path: 'b.md', left: true } }), { ...none, active: 'b.md' })
assert.deepEqual(back({ active: null, other: { path: 'b.md', left: false } }).other, { path: 'b.md', left: false }) // Home beside a file
assert.deepEqual(back({ active: 'a.md', other: { path: null, left: false } }).other, { path: null, left: false })
assert.equal(back({ active: null, other: { path: null, left: false } }).other, null)
assert.deepEqual(back({ active: 'a.md', aside: true, terminal: true }), { ...none, active: 'a.md', aside: true, terminal: true })
assert.equal(back({ active: 'a.md', other: { path: 'b.md', left: true }, aside: true, terminal: true }).terminal, false) // two sides at most

assert.equal(limit(0.5, 1000), 0.5)
assert.equal(limit(0, 1000), 0.22)
assert.equal(limit(1, 1000), 0.78)
assert.equal(limit(0.1, 300), 0.5)
assert.equal(limit(0.9, 0), 0.5)

const all = () => true
assert.equal(companion('c', ['a', 'b', 'c'], ['c'], all), 'b')
assert.equal(companion('c', ['a', 'b', 'c'], ['c'], (p) => p !== 'b'), 'a')
assert.equal(companion('c', ['c'], ['x', 'c', 'y'], all), 'x')
assert.equal(companion('c', ['c'], ['c', 'y'], all), 'y')
assert.equal(companion('c', ['c'], ['c'], all), null)
