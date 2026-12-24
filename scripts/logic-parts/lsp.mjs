// File addresses as language servers write them (frontend/src/lib/uri.ts).
import assert from 'node:assert/strict'
import { locate, toUri } from '../../frontend/src/lib/uri.ts'

const inside = (path) => ({ inside: true, path }), outside = (path) => ({ inside: false, path })
const roots = {
  'C:\\Users\\me\\My Notes': 'file:///c%3A/Users/me/My%20Notes',
  '\\\\?\\C:\\Work': 'file:///c%3A/Work',
  '\\\\server\\share\\Notes': 'file://server/share/Notes',
  '\\\\?\\UNC\\server\\share\\Notes': 'file://server/share/Notes',
  '/home/me/My Notes': 'file:///home/me/My%20Notes',
  '/home/नोट/é': 'file:///home/%E0%A4%A8%E0%A5%8B%E0%A4%9F/%C3%A9',
}
for (const [root, uri] of Object.entries(roots)) {
  assert.equal(toUri(root), uri)
  for (const path of ['a.rs', 'src/नोट #1 100% (é) & [x]?.py', 'a b/c+d;e=f.ts']) {
    assert.ok(/^[\x21-\x7e]+$/.test(toUri(root, path)))
    assert.deepEqual(locate(root, toUri(root, path)), inside(path), `${root} ${path}`)
  }
}
// The same file, as different servers write it.
const win = 'C:\\Users\\me\\My Notes'
for (const uri of ['file:///c%3A/Users/me/My%20Notes/src/é.rs', 'file:///C:/Users/me/My%20Notes/src/%C3%A9.rs', 'file:///c:/users/ME/my notes/src/é.rs'])
  assert.deepEqual(locate(win, uri), inside('src/é.rs'), uri)
assert.deepEqual(locate(win, 'file:///C:/Users/me/My%20Notes%202/a.rs'), outside('c:\\Users\\me\\My Notes 2\\a.rs'))
assert.deepEqual(locate(win, 'file:///c%3A/Users/me/My%20Notes/../secret.txt'), outside('c:\\Users\\me\\secret.txt'))
assert.deepEqual(locate('/home/me/Notes', 'file:///usr/lib/a.py'), outside('/usr/lib/a.py'))
assert.deepEqual(locate('/home/me/Notes', 'file:///home/me/notes/a.py'), outside('/home/me/notes/a.py'))
assert.deepEqual(locate('/home/me', 'file:///home/me/a%5Cb.py'), inside('a\\b.py')) // a backslash is a letter there
for (const bad of ['', 'x', 'https://a.b/c', 'untitled:x', 'file:///c%3A/Users/me/My%20Notes/..%2Fsecret', 'file:///c%3A/Users/me/My%20Notes/..%5Csecret', 'file:///c:/%E0%A4%A', 'file:///c:/a%00b'])
  assert.equal(locate(win, bad), null, bad)
