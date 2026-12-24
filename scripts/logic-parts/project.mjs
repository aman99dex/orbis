// Which addresses the preview takes, and which it hears in terminal output (lib/project.ts).
import assert from 'node:assert/strict'
import { listener, localAddress, printed, shown } from '../../frontend/src/lib/project.ts'

for (const [typed, want] of [
  ['localhost:3000', 'http://localhost:3000/'], [' https://127.0.0.1:8443/a?b=1#c ', 'https://127.0.0.1:8443/a?b=1#c'],
  ['HTTP://LOCALHOST:5173', 'http://localhost:5173/'], ['http://[::1]:8000/x', 'http://localhost:8000/x'],
]) assert.equal(localAddress(typed), want, typed)
for (const bad of [
  '', 'localhost', 'http://localhost', 'evil.com:80', 'http://localhost.evil.com:80', 'http://localhost:80@evil.com', 'http://evil.com@localhost:80',
  'http://localhost:80\\@evil.com', 'http://tauri.localhost:80', 'http://vault.localhost:1', 'http://ipc.localhost:1', 'http://127.0.0.2:80', 'http://0.0.0.0:80',
  'file://localhost:80', 'javascript://localhost:80/%0aalert(1)', 'http://localhost:0', 'http://localhost:70000', 'http://localhost:80 http://evil.com',
]) assert.equal(localAddress(bad), null, bad)

let seen = []
printed.subscribe((v) => (seen = v))
const hear = listener(), say = (s) => hear(new TextEncoder().encode(s))
say('  \x1b[32m➜\x1b[39m  Local:   \x1b[36mhttp://localhost:\x1b[1m51')
assert.deepEqual(seen, [], 'half a port is not an address')
say('73\x1b[22m/\x1b[39m\x1b[K\r\n')
assert.deepEqual(seen, ['http://localhost:5173/'])
say('Serving HTTP on 0.0.0.0 port 8000 (http://0.0.0.0:8000/) ...\r\n')
assert.equal(seen[0], 'http://localhost:8000/')
say('go to http://127.0.0.1:4000.\x1b[2;1Hsee http://evil.com:80/ and http://localhost:80@evil.com \r\n')
assert.deepEqual(seen, ['http://127.0.0.1:4000/', 'http://localhost:8000/', 'http://localhost:5173/'])
say('http://localhost:5173/ again\r\n')
assert.equal(seen.length, 3)

// Addresses without a gap between them, as hostile output could be: every terminal is read this way.
const began = performance.now()
listener()(new TextEncoder().encode('http://localhost:1/'.repeat(3500)))
assert.ok(performance.now() - began < 500, `64 KB of addresses took ${Math.round(performance.now() - began)} ms`)

// What can't be seen, or turns text around, is shown as a mark.
assert.equal(shown('a\u202Eb\u200Bc\uFEFF\u2066d é नमस्ते'), 'a\uFFFDb\uFFFDc\uFFFD\uFFFDd é नमस्ते')
