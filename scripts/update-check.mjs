// Updates the real, installed app from one version to the next, on Windows, macOS and Linux, and looks at the
// result: the version that runs, the folder, the typed text. Only .github/workflows/update-test.yml runs it, on
// GitHub's machines: it installs and replaces Orbis. scripts/update-parts/ has what differs between the systems.
//   node scripts/update-check.mjs DIR          DIR has 0.0.1.EXT, 0.0.2.EXT and 0.0.2.EXT.sig, throwaway versions
//   node scripts/update-check.mjs --real FILE 0.5.1 0.5.2   the published 0.5.1 in FILE updates itself to 0.5.2
//   node scripts/update-check.mjs --blocked APP WORDS       this copy can't replace itself, and says WORDS (a pattern)
import { createHash } from 'node:crypto'
import { createServer } from 'node:http'
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'
import { tmpdir } from 'node:os'
import { PLATFORM, altered, sleep, until } from './update-parts/util.mjs'

const [dir, ...rest] = process.argv.slice(2), real = dir.startsWith('--')
if (!process.env.CI) throw new Error('This replaces the installed Orbis. It only runs on GitHub (set CI=1 on a machine you can throw away).')
const system = { win32: 'windows', darwin: 'macos', linux: 'linux' }[process.platform]
const ui = (await import(`./update-parts/${system}.mjs`)).default({
  name: real ? 'orbis' : 'orbis-update-test', product: real ? 'Orbis' : 'OrbisUpdateTest', exe: dir === '--blocked' ? rest[0] : undefined,
})
let fails = 0
const check = (n, ok, extra = '') => { if (!ok) fails++; console.log(`${ok ? 'PASS' : 'FAIL'}  ${n}${extra !== '' ? `  (${extra})` : ''}`) }
const says = (t, ms = 60000) => until(async () => (await ui.line())?.includes(t), ms)
const line = async () => String(await Promise.resolve().then(ui.line).catch((e) => e.message)).slice(0, 600)
const shot = async (n) => { mkdirSync('shots', { recursive: true }); await ui.shot(`shots/${basename(dir)}-${n}.png`) }
const ask = () => ui.palette('Check for updates', 'Check for updates')
const sha = (b) => createHash('sha256').update(b).digest('hex')

// The real path: macOS's temporary folder is behind a link.
const root = realpathSync(mkdtempSync(join(tmpdir(), 'orbis-update-')))
writeFileSync(join(root, 'Home.md'), '# Home\n\nFirst line.\n')
const TYPED = 'typed just before', LONG = 'sleep 4321'
const typed = () => readFileSync(join(root, 'Home.md'), 'utf8').includes(TYPED)
const sleeping = () => execFileSync('ps', ['-axo', 'command=']).toString().split('\n').some((l) => l.trim() === LONG)

/** From "is downloaded" to the new version running. `whole` is the SHA-256 of the file it should now be, where that is one file. */
async function restart(to, whole) {
  await ui.palette('Home', 'Home'); await ui.edit('First line.')
  const terminal = system !== 'windows' // there the installer ends everything, and the first test of it has passed
  if (terminal) {
    await ui.terminal(LONG)
    check('(a program runs in the terminal)', await until(sleeping, 30000))
    await ui.press('Restart to install')
    check('it is warned about first, and nothing is installed', await until(async () => (await ui.all()).includes('Click Restart to install again'), 30000) && ui.version() !== to)
  }
  const [old] = ui.running(), started = Date.now()
  // The app may be gone before it answers this.
  await Promise.race([ui.typeAndPress(TYPED, 'Restart to install').catch((e) => console.log(`      ${e.message}`)), sleep(20000)])
  const fresh = () => { const r = ui.running(); return r.length === 1 && r[0].id !== old.id && ui.version() === to && r[0] }
  let now = await until(fresh, 15000)
  // The warning only holds for 15 seconds, which a slow machine can use up.
  if (!now && terminal && ui.version() !== to) await (ui.pressTwice ?? ui.press)('Restart to install').catch(() => {})
  now ||= await until(fresh, 120000)
  check(`it installs ${to} and starts again by itself`, !!now, `${ui.version()}, ${Math.round((Date.now() - started) / 1000)} s, ${JSON.stringify(ui.running())}`)
  check('what was typed just before is saved', typed())
  check('it opens the same folder', !!now && now.command.includes(root), now?.command)
  if (terminal) check('what ran in the terminal is ended', await until(() => !sleeping(), 10000))
  if (ui.file) check('the file is the published one, whole', sha(readFileSync(ui.file)) === whole)
  await sleep(3000)
  check('and it stays open', ui.running()[0]?.id === now?.id)
  await ui.attach(root)
  const left = ui.leftovers(to)
  check('nothing is left behind', !left, left)
  await ask()
  check('the new one says it is up to date', await says('Orbis is up to date.', 30000), await line()); await shot('after')
  check('and the text is still there', typed())
}

let server
try {
  if (dir === '--blocked') {
    await ui.start(root); await ask()
    const wanted = new RegExp(rest[1])
    check('it says why it can’t update itself', await until(async () => wanted.test(await ui.line()), 60000), await line())
    check('and offers the download page, nothing to download here', (await ui.line()).includes('Download page') && !(await ui.line()).replace('Download page', '').includes('Download'))
    await shot('blocked')
  } else if (real) {
    const [file, FROM, TO] = rest
    if (FROM === TO) throw new Error(`${TO} is the newest: there is nothing to update to`)
    const sums = await (await fetch(`https://github.com/aman99dex/orbis/releases/download/v${TO}/SHA256SUMS.txt`)).text()
    ui.install(file)
    check(`${FROM} is installed`, ui.version() === FROM, ui.version())
    await ui.start(root)
    check(`it finds ${TO} by itself`, await says(`Orbis ${TO} is available`), await line()); await shot('available')
    await ui.press('Download')
    check('the published file is taken, so its signature is right', await says(`Orbis ${TO} is downloaded`, 300000), await line())
    check('and nothing is installed before the click', ui.version() === FROM)
    await restart(TO, ui.file && sums.split('\n').find((l) => l.endsWith(' Orbis-linux-x86_64.AppImage'))?.split(' ')[0])
  } else {
    const file = readFileSync(join(dir, `0.0.2${ui.ext}`)), signature = readFileSync(join(dir, `0.0.2${ui.ext}.sig`), 'utf8').trim()
    let announced = '0.0.3', changed = false
    server = createServer((req, res) => {
      if (req.url === '/latest.json') return res.end(JSON.stringify({ version: announced, platforms: { [PLATFORM]: { url: 'http://127.0.0.1:8765/file', signature } } }))
      const b = changed ? altered(file) : file
      res.setHeader('content-length', b.length); res.end(b)
    }).listen(8765, '127.0.0.1')

    ui.install(join(dir, `0.0.1${ui.ext}`))
    check('0.0.1 installs', ui.version() === '0.0.1', ui.version())
    await ui.start(root)
    check('it finds a newer version by itself', await says('Orbis 0.0.3 is available'), await line()); await shot('available')
    await ui.press('Download')
    check('a 0.0.2 file that claims to be 0.0.3 is refused', await says('Couldn’t install the update'), await line())
    announced = '0.0.2'; changed = true
    await ask()
    check('0.0.2 is offered', await says('Orbis 0.0.2 is available'), await line())
    await ui.press('Download')
    check('a changed file is refused', await says('Couldn’t install the update'), await line())
    check('and nothing was installed', ui.version() === '0.0.1' && ui.running().length === 1, ui.version())
    changed = false
    await ui.press('Download')
    check('the right file is taken', await says('Orbis 0.0.2 is downloaded'), await line()); await shot('downloaded')
    check('and still nothing is installed before the click', ui.version() === '0.0.1')
    await restart('0.0.2', sha(file))
  }
} catch (e) { check('the test ran to its end', false, e.stack); try { await shot('failed') } catch {} }
server?.close(); ui.close()
for (const p of ui.running()) try { process.kill(p.id) } catch {}
console.log(fails ? `${fails} FAILED` : 'ALL PASSED'); process.exit(fails ? 1 : 0)
