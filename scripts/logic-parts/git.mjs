// How two versions of a file are laid side by side.
import assert from 'node:assert/strict'
import { diffLines } from '../../frontend/src/lib/changes.ts'
import { endings, fold, lines, rows, seen, seenName } from '../../frontend/src/lib/gitRows.ts'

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

// Hidden characters are written out; joiners only where nothing else differs.
assert.equal(seen('if (admin\u202E \u2066// x\u2069)\t\x1b'), 'if (admin[U+202E] [U+2066]// x[U+2069])\t[U+001B]')
for (const c of '\u202A\u202E\u2066\u2069\u200B\u200E\u200F\u2060\uFEFF\u061C\x00\x7F\r') assert.match(seen(`a${c}b`), /^a\[U\+[0-9A-F]{4}\]b$/)
const plain = 'नोट é क्‍ष می‌خواهم 👩‍💻\tx'
assert.equal(seen(plain), plain)
assert.equal(seen(plain, plain + 'more'), plain)
assert.deepEqual([seen('a\u200Db', 'ab'), seen('ab', 'a\u200Db')], ['a[U+200D]b', 'ab'])
assert.equal(seenName('a\nb\u202Egpj.md'), 'a[U+000A]b[U+202E]gpj.md')

assert.equal(endings('a\nb\n', 'a\r\nb\r\n', true), 'Only the line endings changed, from LF to CRLF.')
assert.equal(endings('a\r\nb\r\n', 'a\nc\n', false), 'The line endings changed too, from CRLF to LF.')
assert.equal(endings('a\nb\n', 'a\nc\n', false), '')
assert.equal(endings('a\nb', 'a\nb\n', true), 'The last line now ends with a line break.')
assert.equal(endings('a\r\nb\n', 'a\nb\r\n', true), 'Only some line endings changed.')
