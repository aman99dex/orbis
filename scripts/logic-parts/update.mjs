// latest.json (scripts/latest-json.mjs) from made-up .sig files.
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { latest } from '../latest-json.mjs'

// Shaped like minisign's: a comment, then base64 of algorithm, key id and the rest.
const minisign = (id, rest, version) => Buffer.from(`untrusted comment: made up\n${Buffer.concat([Buffer.from('Ed'), Buffer.alloc(8, id), Buffer.alloc(rest, 9)]).toString('base64')}\n${version ? `trusted comment: timestamp:1\tfile:x\tversion:${version}\n` : ''}`).toString('base64')
const key = minisign(1, 32), dir = mkdtempSync(join(tmpdir(), 'orbis-latest-'))
try {
  const names = ['Orbis-Setup-windows-x64.exe', 'Orbis-macos-universal.app.tar.gz', 'Orbis-linux-x86_64.AppImage']
  const sign = (signature) => { for (const n of names) writeFileSync(join(dir, `${n}.sig`), signature + '\n') }
  const sig = minisign(1, 64, '1.2.3'), at = (n) => ({ url: `https://x.test/v1.2.3/${n}`, signature: sig })
  sign(sig)
  assert.deepEqual(latest(dir, '1.2.3', 'https://x.test/v1.2.3', key), {
    version: '1.2.3',
    platforms: { 'windows-x86_64': at(names[0]), 'darwin-x86_64': at(names[1]), 'darwin-aarch64': at(names[1]), 'linux-x86_64': at(names[2]) },
  })
  assert.throws(() => latest(dir, 'v1.2.3', 'u', key), /not a version/)
  assert.throws(() => latest(dir, '1.2.3', 'u', ''), /pubkey/)
  assert.throws(() => latest(dir, '1.2.3', 'u', minisign(2, 32)), /another key/)
  // While the key is being replaced, the old one signs and the app already carries the new one.
  assert.equal(latest(dir, '1.2.3', 'u', minisign(2, 32), key).version, '1.2.3')
  assert.throws(() => latest(dir, '1.2.3', 'u', key, minisign(2, 32)), /previous/)
  sign(minisign(1, 64, '1.2.2'))
  assert.throws(() => latest(dir, '1.2.3', 'u', key), /--app-version/)
  sign(minisign(1, 64))
  assert.throws(() => latest(dir, '1.2.3', 'u', key), /--app-version/)
  sign(sig)
  rmSync(join(dir, `${names[1]}.sig`))
  assert.throws(() => latest(dir, '1.2.3', 'u', key), /ENOENT/)
} finally {
  rmSync(dir, { recursive: true, force: true })
}
console.log('latest.json: ok')
