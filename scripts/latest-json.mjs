// latest.json, which an installed Orbis asks for to learn of a newer one (docs/updates.md).
//
//   node scripts/latest-json.mjs DIR VERSION BASE_URL
//
// DIR holds the three files and their .sig files; BASE_URL is where they will be downloaded from.
// `--check FILE.sig` only says whether that signature was made with the key in tauri.conf.json.
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const FILES = {
  'windows-x86_64': 'Orbis-Setup-windows-x64.exe',
  'darwin-x86_64': 'Orbis-macos-universal.app.tar.gz',
  'darwin-aarch64': 'Orbis-macos-universal.app.tar.gz',
  'linux-x86_64': 'Orbis-linux-x86_64.AppImage',
}

const PREVIOUS = 'src-tauri/update-key.previous.pub'

// A minisign key or signature as Tauri writes it: base64 of a text whose second line is base64
// of two bytes of algorithm, then the key's eight-byte id.
const keyId = (text) => Buffer.from(Buffer.from(text, 'base64').toString().split('\n')[1] ?? '', 'base64').subarray(2, 10).toString('hex')

// What `signer sign --app-version` wrote into the part of the signature that is itself signed.
const signedVersion = (signature) => Buffer.from(signature, 'base64').toString().match(/^trusted comment:.*\tversion:([^\t\r\n]*)/m)?.[1]

// `previous` is the key installed copies still have, while it is being replaced (docs/updates.md).
export function latest(dir, version, base, pubkey, previous) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`not a version: ${version}`)
  if (!pubkey) throw new Error('there is a signing key, but tauri.conf.json has no plugins.updater.pubkey: no installed Orbis could use this')
  const platforms = {}
  for (const [platform, file] of Object.entries(FILES)) {
    const signature = readFileSync(join(dir, `${file}.sig`), 'utf8').trim()
    // Both caught here, or every installed Orbis would refuse the update.
    if (keyId(signature) !== keyId(previous || pubkey)) throw new Error(`${file} was signed with another key than the one in ${previous ? PREVIOUS : 'tauri.conf.json'}`)
    if (signedVersion(signature) !== version) throw new Error(`${file} wasn't signed for version ${version}: sign it with --app-version`)
    platforms[platform] = { url: `${base}/${file}`, signature }
  }
  return { version, platforms }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [dir, version, base] = process.argv.slice(2)
  const root = new URL('../', import.meta.url)
  const pubkey = JSON.parse(readFileSync(new URL('src-tauri/tauri.conf.json', root), 'utf8')).plugins?.updater?.pubkey
  if (dir === '--check') {
    const same = !!pubkey && keyId(readFileSync(version, 'utf8').trim()) === keyId(pubkey)
    console.log(same ? 'Signed with the key in tauri.conf.json.' : 'NOT signed with the key in tauri.conf.json.')
    process.exit(same ? 0 : 1)
  }
  const old = new URL(PREVIOUS, root)
  const previous = existsSync(old) ? readFileSync(old, 'utf8').trim() : undefined
  writeFileSync(join(dir, 'latest.json'), JSON.stringify(latest(dir, version, base, pubkey, previous), null, 2) + '\n')
}
