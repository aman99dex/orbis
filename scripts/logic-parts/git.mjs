// How two versions of a file are laid side by side.
import assert from 'node:assert/strict'
import { diffLines } from '../../frontend/src/lib/changes.ts'
import { fold, lines, rows } from '../../frontend/src/lib/gitRows.ts'

const show = (a, b, h = diffLines(lines(a), lines(b))) => rows(lines(a), lines(b), h).map((r) => `${r.a ?? '-'}${r.old}|${r.b ?? '-'}${r.now}${r.same ? '' : '*'}`)
assert.deepEqual(show('x\ny\nz\n', 'x\nY\nnew\nz\n'), ['1x|1x', '2y|2Y*', '-|3new*', '3z|4z'])
assert.deepEqual(show('x\ny\n', 'x\n'), ['1x|1x', '2y|-*'])
assert.deepEqual(show('', 'a\n'), ['-|1a*'])
assert.deepEqual(show('a\r\nb\r\n', 'a\nb'), ['1a|1a', '2b|2b'])
assert.deepEqual(show('a\nb', 'c', null), ['1a|1c*', '2b|-*'])

const long = Array.from({ length: 40 }, (_, i) => `l${i}`)
const parts = (b) => fold(rows(long, b, diffLines(long, b))).map((p) => (p.hidden ? 'hidden ' : '') + p.rows.length)
assert.deepEqual(parts(long.with(20, 'X')), ['hidden 17', '7', 'hidden 16'])
assert.deepEqual(parts(long.with(0, 'X').with(39, 'X')), ['4', 'hidden 32', '4'])
assert.deepEqual(parts(long.with(3, 'X').with(11, 'X')), ['15', 'hidden 25'], 'a stretch too short to be worth hiding stays')
for (const b of [long.with(5, 'X'), long.slice(3), []]) assert.equal(fold(rows(long, b, diffLines(long, b))).reduce((n, p) => n + p.rows.length, 0), rows(long, b, diffLines(long, b)).length)
