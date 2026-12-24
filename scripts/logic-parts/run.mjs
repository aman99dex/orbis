// Asserts for running code (frontend/src/lib/runPlan.ts).
import assert from 'node:assert/strict'
import { blockEnding, cargoArgs, endingOf, fences, fill, keepOutput, kindOf, misread, words } from '../../frontend/src/lib/runPlan.ts'
import { hideComments } from '../../frontend/src/lib/obsidian.ts'

assert.deepEqual(words('uv run {file}'), ['uv', 'run', '{file}'])
assert.deepEqual(words(`  "my tool" --x='a b' C:\\bin\\x ""  `), ['my tool', '--x=a b', 'C:\\bin\\x', ''])
assert.deepEqual(words('a && b | c $X "open'), ['a', '&&', 'b', '|', 'c', '$X', 'open'])
assert.deepEqual(words('   '), [])
assert.deepEqual(fill(['node', '{file}', '--f={file}'], './a $& b.js'), ['node', './a $& b.js', '--f=./a $& b.js'])
assert.equal(endingOf('a.b/C.PY'), 'py')
assert.equal(endingOf('a.b/Makefile'), '')
for (const e of ['constructor', '__proto__', 'md', 'html', '']) assert.equal(kindOf(e), null, e)
assert.deepEqual(['python', 'JavaScript', 'ts', 'bash', 'pwsh', 'golang', 'java', 'output', 'rust', 'rs', 'constructor', ''].map(blockEnding), ['py', 'js', 'ts', 'sh', 'ps1', 'go', 'java', null, null, null, null, null])
assert.deepEqual(cargoArgs('src/main.rs', ['Cargo.toml']), [])
assert.deepEqual(cargoArgs('a/b/src/x.rs', ['Cargo.toml', 'a/b/Cargo.toml']), ['--manifest-path', './a/b/Cargo.toml'])
assert.equal(cargoArgs('a/main.rs', ['b/Cargo.toml']), null)

const note = '```py\na\n```\n\n```py\na\n```\n```output\nold\n```\ntail\n'
assert.deepEqual(fences(note).map((f) => [f.lang, f.nth]), [['py', 0], ['py', 1], ['output', 0]])
const py = (nth) => ({ lang: 'py', code: 'a\n', nth })
assert.equal(keepOutput(note, 0, py(1), 'new\n\n'), '```py\na\n```\n\n```py\na\n```\n```output\nnew\n```\ntail\n')
assert.equal(keepOutput(note, 0, py(0), 'new'), '```py\na\n```\n```output\nnew\n```\n\n```py\na\n```\n```output\nold\n```\ntail\n')
assert.equal(keepOutput(note, 0, py(2), 'x'), null)
assert.equal(keepOutput(note, 0, { ...py(0), code: 'b\n' }, 'x'), null)
// Frontmatter and Windows line ends stay; the file may end at the fence.
const front = '---\r\ntitle: T\r\n---\r\n```js\r\n1\r\n```'
assert.equal(keepOutput(front, front.indexOf('```'), { lang: 'js', code: '1\n', nth: 0 }, 'a\r\nb  '), front + '\r\n```output\r\na\r\nb\r\n```\r\n')
assert.equal(keepOutput('\uFEFF```js\n1\n```\n', 0, { lang: 'js', code: '1\n', nth: 0 }, 'o'), '\uFEFF```js\n1\n```\n```output\no\n```\n')
assert.equal(keepOutput('```js\n1\n```\n', 0, { lang: 'js', code: '1\n', nth: 0 }, '\n  \n  a\n\n'), '```js\n1\n```\n```output\n  a\n```\n')
// PowerShell: a scripts-allowed-if-local policy (not Bypass), pwsh first, and 5.1 never reads what it would misread.
assert.deepEqual(kindOf('ps1').tries, ['pwsh -ExecutionPolicy RemoteSigned -File {file}', 'powershell -ExecutionPolicy RemoteSigned -File {file}'])
assert.equal(misread('powershell', 'Write-Output "a \u2014"'), true)
assert.equal(misread('PowerShell.exe', 'caf\u00e9'), true)
assert.equal(misread('powershell', '\uFEFFWrite-Output "a \u2014"'), false)
assert.equal(misread('powershell', 'Write-Output 1'), false)
assert.equal(misread('pwsh', '\u2014'), false)
// An example or a second program is run by name.
assert.deepEqual(cargoArgs('examples/x.rs', ['Cargo.toml']), ['--example', 'x'])
assert.deepEqual(cargoArgs('a/src/bin/y/main.rs', ['a/Cargo.toml']), ['--manifest-path', './a/Cargo.toml', '--bin', 'y'])
assert.deepEqual(cargoArgs('src/bin/y/util.rs', ['Cargo.toml']), [])
assert.deepEqual(cargoArgs('examples/x.rs', ['examples/Cargo.toml']), ['--manifest-path', './examples/Cargo.toml'])
// A lone \r ends a line, as it does for markdown-it.
assert.equal(keepOutput('a\rb\r```js\n1\n```\ntail\n', 0, { lang: 'js', code: '1\n', nth: 0 }, 'o'), 'a\rb\r```js\n1\n```\n```output\no\n```\ntail\n')
assert.equal(keepOutput('```js\r1\r```\r', 0, { lang: 'js', code: '1\n', nth: 0 }, 'o'), '```js\r1\r```\r```output\no\n```\n')
// Never into a comment the page hides.
for (const [open, shut] of [['%%', '%%'], ['<!--', '-->']]) {
  const hidden = `${open}\n\`\`\`js\n1\n\`\`\`\n${shut}\n\n\`\`\`js\n1\n\`\`\`\n`
  assert.equal(keepOutput(hidden, 0, { lang: 'js', code: '1\n', nth: 0 }, 'o', hideComments), hidden + '```output\no\n```\n', open)
}
// Never closed: nothing is written.
assert.equal(keepOutput('```js\n1\n', 0, { lang: 'js', code: '1\n', nth: 0 }, 'o'), null)
// In a list and a quote the output keeps their depth; tildes work too.
const js = { lang: 'js', code: '1\n', nth: 0 }
assert.equal(keepOutput('- ```js\n  1\n  ```\n- next\n', 0, js, 'a\n\nb'), '- ```js\n  1\n  ```\n  ```output\n  a\n  \n  b\n  ```\n- next\n')
assert.equal(keepOutput('> ~~~js\n> 1\n> ~~~\n>\n> ```output\n> old\n> ```\n', 0, js, 'n'), '> ~~~js\n> 1\n> ~~~\n>\n> ```output\n> n\n> ```\n')
// An output block further down, or at another depth, is someone else's.
assert.match(keepOutput('```js\n1\n```\ntext\n```output\nkeep\n```\n', 0, js, 'n'), /n\n```\ntext\n```output\nkeep/)
assert.match(keepOutput('```js\n1\n```\n> ```output\n> keep\n> ```\n', 0, js, 'n'), /n\n```\n> ```output\n> keep/)
// Whatever was printed stays inside the block.
for (const out of ['```', '````\n# not a heading\n```', 'a ``` b', '    ```\n~~~']) {
  const kept = keepOutput('```js\n1\n```\nafter\n', 0, js, out)
  const found = fences(kept)
  assert.equal(found.length, 2, out)
  assert.equal(found[1].code, out + '\n', out)
  assert.ok(kept.endsWith('after\n'))
}
assert.ok(keepOutput('```js\n1\n```\n', 0, js, 'x'.repeat(300_000)).length < 101_000)
