// Asserts for the reader's pure logic (frontend/src/lib/changes.ts).  node scripts/ui-logic-check.mjs
import assert from 'node:assert/strict'
import MarkdownIt from 'markdown-it'
import { agentName, anchors, bodyOffset, diffLines, findFile, frontmatterLength, keepEdits, keepEndings, markBlocks, splitSlides, stripFrontmatter, tasks, toggleTask, wikilinks } from '../frontend/src/lib/changes.ts'
import { hideComments, section } from '../frontend/src/lib/obsidian.ts'
import { dropPoint, isMod } from '../frontend/src/lib/platform.ts'

// Diff: applying the hunks to the old lines must give the new ones, for random edits.
const apply = (a, b, hunks) => {
  let ai = 0, bi = 0
  const out = []
  for (const h of hunks) {
    while (bi < h.start) { assert.equal(a[ai], b[bi]); out.push(a[ai++]); bi++ }
    assert.deepEqual(a.slice(ai, ai + h.removed.length), h.removed)
    ai += h.removed.length
    while (bi < h.end) out.push(b[bi++])
  }
  return out.concat(a.slice(ai))
}
let seed = 1
const rnd = (n) => (seed = (seed * 48271) % 2147483647) % n
for (let t = 0; t < 3000; t++) {
  const gen = () => Array.from({ length: rnd(14) }, () => 'abcd'[rnd(4)])
  const a = gen(), b = gen()
  assert.deepEqual(apply(a, b, diffLines(a, b)), b, `${a} -> ${b}`)
}
assert.deepEqual(diffLines(['a', 'b'], ['a', 'b']), [])
// Each line keeps its own ending; new lines get the commonest.
const mixed = 'a\r\nb\nc\r\nd\r\n'
assert.equal(keepEndings(mixed, 'a\nb\nc\nd\n'), mixed)
assert.equal(keepEndings(mixed, 'aX\nb\nc\nd\n'), 'aX\r\nb\nc\r\nd\r\n')
assert.equal(keepEndings(mixed, 'a\nb\nnew\nc\nd\n'), 'a\r\nb\nnew\r\nc\r\nd\r\n')
assert.equal(keepEndings('a\rb\rc', 'a\nbX\nc\nd'), 'a\rbX\rc\rd')
assert.equal(keepEndings('one', 'one\ntwo'), 'one\ntwo')
for (let i = 0; i < 20000; i++) { // whatever the mixture and the edit, the lines come back as typed
  const pick = (a) => a[Math.floor(Math.random() * a.length)]
  const old = Array.from({ length: pick([0, 1, 3, 6, 9]) }, () => pick(['a', 'b', '']) + pick(['\n', '\r\n', '\r'])).join('') + pick(['', 'z'])
  const plain = old.replace(/\r\n?/g, '\n'), edited = plain.split('\n')
  assert.equal(keepEndings(old, plain), old)
  edited.splice(pick([0, 1, 2, 5]), pick([0, 1, 2]), ...pick([[], ['x'], ['', ''], ['a', '']]))
  assert.equal(keepEndings(old, edited.join('\n')).replace(/\r\n?/g, '\n'), edited.join('\n'))
}
assert.deepEqual(diffLines(['a', 'c'], ['a', 'b', 'c']), [{ start: 1, end: 2, removed: [] }])
assert.deepEqual(diffLines(['a', 'b', 'c'], ['a', 'c']), [{ start: 1, end: 1, removed: ['b'] }])
// Too different: give up rather than hang; far-apart edits in a long file stay cheap.
assert.equal(diffLines(Array.from({ length: 2000 }, (_, i) => `a${i}`), Array.from({ length: 2000 }, (_, i) => `b${i}`)), null)
const long = Array.from({ length: 50000 }, (_, i) => `line ${i}`)
const edited = long.slice(); edited[1] = 'x'; edited[49998] = 'y'
assert.equal(diffLines(long, edited).length, 2)

// Block marking.
const before = ['# T', '', 'one', '', 'two', '', 'three']
const after = ['# T', '', 'one', '', 'new', '', 'three!']
const ranges = [[0, 1], [2, 3], [4, 5], [6, 7]]
let m = markBlocks(ranges, diffLines(before, after), after)
assert.deepEqual(m.blocks.map((b) => b.changed), [false, false, true, true])
assert.match(m.blocks[2].removed, /two/)
m = markBlocks([[0, 1]], diffLines(before, ['# T']), ['# T'])
assert.equal(m.blocks[0].changed, false)
assert.match(m.tail, /one[\s\S]*three/)

// Checkboxes.
const doc = '\uFEFF---\r\ntitle: x\r\n---\r\n- [ ] a\r\n\r\n```\r\n- [ ] in code\r\n```\r\n> 1. [x] quoted\r\n'
const md = new MarkdownIt().use(tasks).use(anchors)
const body = stripFrontmatter(doc)
const lines = [...md.render(body).matchAll(/data-line="(\d+)"/g)].map((x) => bodyOffset(doc) + +x[1])
assert.deepEqual(lines, [3, 8], 'only real task items, never the fenced one')
assert.equal(toggleTask(doc, 3, true), doc.replace('- [ ] a', '- [x] a'))
assert.equal(toggleTask(doc, 8, false), doc.replace('[x] quoted', '[ ] quoted'))
assert.equal(toggleTask(doc, 4, true), null)
assert.equal(toggleTask('- - [ ] x', 0, true), '- - [x] x')

// Heading ids.
assert.deepEqual([...md.render('## Who does what?\n\n## Who does what\n').matchAll(/id="([^"]+)"/g)].map((x) => x[1]), ['h-who-does-what', 'h-who-does-what-1'])

// Slides.
assert.deepEqual(splitSlides('# a\ntext\n## b\nmore\n### c'), ['# a\ntext', '## b\nmore\n### c'])
assert.deepEqual(splitSlides('a\n\n---\n\n# b\n---\n'), ['a', '# b'])
assert.deepEqual(splitSlides('# a\n```sh\n# comment\n---\n```\n## b'), ['# a\n```sh\n# comment\n---\n```', '## b'])

assert.equal(agentName('claude-code'), 'Claude Code')
assert.equal(agentName('my-bot'), 'my-bot')
// Wikilinks: never inside code; tables, headings and image embeds work.
const w = new MarkdownIt().use(wikilinks).use(anchors)
for (const code of ['```bash\n[[ -f "$x" ]]\n```', '```toml\n[[package]]\n```', '`[[a]]`', '    [[a]]']) assert.doesNotMatch(w.render(code), /orbis-wiki/, code)
assert.match(w.render('[[work/Plan#Next steps|the plan]]'), /<a href="orbis-wiki:work%2FPlan#Next%20steps">the plan<\/a>/)
assert.match(w.render('| a |\n|---|\n| [[note\\|alias]] |'), /<a href="orbis-wiki:note">alias<\/a>/)
assert.match(w.render('[[note\\|alias]]'), /href="orbis-wiki:note">alias</)
assert.match(w.render('[[#Here]]'), /<a href="#Here">Here<\/a>/)
assert.match(w.render('![[pics/cat.png|200]]'), /<img data-embed="pics\/cat.png" alt="pics\/cat.png" width="200">/)
assert.match(w.render('![[other note]]'), /<a href="orbis-wiki:other%20note" data-transclude="">/)
assert.match(w.render('![[pics/cat.png|300x200]]'), / width="300" height="200">/)
assert.match(w.render('![[x" onerror="y.png]]'), /data-embed="x&quot; onerror=&quot;y.png"/)

// Finding the file a link means.
const files = ['work/Plan.md', 'Plan.md', 'work/today.md', 'art/cat.png', 'deep/er/Idea.md'].map((path) => ({ path, title: path === 'Plan.md' ? 'Top plan' : path }))
assert.equal(findFile(files, 'home.md', 'work/Plan'), 'work/Plan.md')
assert.equal(findFile(files, 'work/today.md', 'plan'), 'work/Plan.md', 'the one beside the note wins')
assert.equal(findFile(files, 'home.md', 'plan'), 'Plan.md')
assert.equal(findFile(files, 'work/today.md', '../art/cat.png'), 'art/cat.png')
assert.equal(findFile(files, 'home.md', 'cat.png'), 'art/cat.png')
assert.equal(findFile(files, 'home.md', 'er/Idea'), 'deep/er/Idea.md')
assert.equal(findFile(files, 'home.md', 'top plan'), 'Plan.md')
assert.equal(findFile(files, 'home.md', 'nope'), null)

// Frontmatter against horizontal rules.
for (const fm of ['---\n---\n', '---\r\n---\r\n', '\uFEFF---\r\ntitle: a\r\ntags:\r\n- x\r\n  - y\r\n# note\r\n\r\nsummary: |\r\n  long\r\n---\r\n', '---\ntitle: a\n---']) {
  assert.equal(frontmatterLength(fm + (fm.endsWith('\n') ? 'body' : '')), fm.length, JSON.stringify(fm))
}
assert.equal(frontmatterLength('---\n# Day one\n\n---\nrest\n'), 0)

for (const rule of ['---\n\nIntro text.\n\n---\n\nMore.\n', '---\nJust a sentence\n---\n', '---\n# Heading\n\ntext\n---\n', '---\n- a list\n---\n', '---\nno closing']) {
  assert.equal(stripFrontmatter(rule), rule, JSON.stringify(rule))
}
assert.equal(stripFrontmatter('\uFEFF# x'), '# x')

// The info panel keeps unsaved typing when its file reloads.
const loaded = { title: 'A', summary: '', tags: ['x'] }, fresh = { title: 'B', summary: 'new', tags: ['y'] }
assert.deepEqual(keepEdits({ title: 'typed', summary: '', tags: ['x'] }, loaded, fresh), { title: 'typed', summary: 'new', tags: ['y'] })
assert.deepEqual(keepEdits({ title: 'A', summary: '', tags: ['x', 'mine'] }, loaded, fresh).tags, ['x', 'mine'])
assert.deepEqual(keepEdits({ title: 'typed' }, null, fresh), fresh)

// Ctrl is the editor's own on a Mac.
const ctrl = { ctrlKey: true, metaKey: false }, meta = { ctrlKey: false, metaKey: true }
assert.deepEqual([isMod(ctrl, 'mac'), isMod(meta, 'mac'), isMod(ctrl, 'windows'), isMod(ctrl, 'linux')], [false, true, true, true])
// A drop lands under the pointer on a scaled screen too.
assert.deepEqual(['windows', 'mac', 'linux'].map((on) => dropPoint({ x: 600, y: 300 }, 2, on)), [[300, 150], [600, 300], [600, 300]])
// Obsidian habits.
assert.equal(hideComments('a %%x%% b\n%%\ny\n%%\nc'), 'a  b\n\n\n\nc')
assert.equal(hideComments('`%%a%%`\n```\n%%b%%\n```\n50% and %% alone'), '`%%a%%`\n```\n%%b%%\n```\n50% and %% alone')
{
  const from = Date.now(), open = '<!-- '.repeat(100_000)
  assert.equal(hideComments(open), open)
  const { parseSlide } = await import('../frontend/src/lib/deck.ts')
  parseSlide('<!-- x\n'.repeat(50_000))
  assert.ok(Date.now() - from < 2000, `unclosed comments take too long: ${Date.now() - from} ms`)
}
assert.equal(hideComments('a\n<!-- step -->\nb\n|||\n|a|b|\n`<!--x-->`'), 'a\n\nb\n\n|a|b|\n`<!--x-->`')
const low = (s) => s.toLowerCase()
assert.equal(section('# A\n## B\nb\n### C\nc\n## D\nd', 'B', low), '## B\nb\n### C\nc')
assert.equal(section('one\n\ntwo\nlines ^x\n\nthree', '^x', low), 'two\nlines ^x')
assert.equal(section('- a ^i\n  - kid\n- b', '^i', low), '- a ^i\n  - kid')
assert.equal(section('para\n\n^y\n\nz', '^y', low), 'para')
assert.equal(section('a', 'nope', low), null)

console.log('ui logic: all passed')

// Slide syntax (frontend/src/lib/deck.ts).
{
  const { parseSlide, themeOf, withTheme } = await import('../frontend/src/lib/deck.ts')
  assert.deepEqual(splitSlides('a\n<!-- notes:\n---\n## x\n-->\n---\nb'), ['a\n<!-- notes:\n---\n## x\n-->', 'b'])
  const s = parseSlide('## T\n\nleft\n<!-- step -->\nmore\n|||\n+ one\n\n<!-- notes: hidden -->\nNote: say this\nand this')
  assert.equal(s.head, '## T')
  assert.equal(s.notes, 'hidden\n\nsay this\nand this')
  assert.deepEqual(s.segments.map((x) => [x.col, x.step, x.md.trim()]), [[0, false, 'left'], [0, true, 'more'], [1, false, '+ one \u2063']])
  assert.equal(parseSlide('# Only\n## heading').layout, 'title')
  assert.equal(parseSlide('![[a.png]]').layout, 'image')
  assert.equal(parseSlide('```\n<!-- step -->\n|||\nNote: code\n```').segments[0].md, '```\n<!-- step -->\n|||\nNote: code\n```')
  assert.equal(parseSlide('Note: mid-slide stays\n\ntext').notes, '')
  for (const [before, after] of [['# a\n', '---\ntheme: dark\n---\n# a\n'], ['---\r\ntags: x\r\n---\r\nb', '---\r\ntheme: dark\r\ntags: x\r\n---\r\nb']]) {
    assert.equal(withTheme(before, 'dark'), after)
    assert.equal(themeOf(after), 'dark')
  }
  assert.equal(withTheme('---\ntags: x\ntheme: paper\n---\nb', ''), '---\ntags: x\n---\nb')
}

// Each scripts/logic-parts/<name>.mjs is more of the same, for one piece.
{
  const { existsSync, readdirSync } = await import('node:fs')
  const dir = new URL('./logic-parts/', import.meta.url)
  for (const f of existsSync(dir) ? readdirSync(dir) : []) await import(new URL(f, dir))
}
