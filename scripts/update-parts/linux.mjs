// The Linux AppImage (or the installed .deb) through WebKitWebDriver, which starts it: Tauri lets itself be driven
// when TAURI_WEBVIEW_AUTOMATION is set, in every build. Needs webkit2gtk-driver, libfuse2 and a display.
import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, copyFileSync, mkdirSync, readdirSync, readlinkSync, renameSync, writeFileSync } from 'node:fs'
import { basename, dirname, join } from 'node:path'
import { homedir, tmpdir } from 'node:os'
import { page, until, windows } from './util.mjs'

const PORT = 4444, ELEMENT = 'element-6066-11e4-a52e-4f735466cecf'
const MOD = { mod: '\uE009', ctrl: '\uE009' }, KEYS = { Enter: '\uE007' }

export default ({ name, product, exe }) => {
  const app = exe ?? join(homedir(), 'Apps', product + '.AppImage')
  let driver, session
  async function ask(method, path, body) {
    const r = await fetch(`http://127.0.0.1:${PORT}${path}`, { method, ...(body ? { body: JSON.stringify(body) } : {}), signal: AbortSignal.timeout(120000) })
    const { value } = await r.json()
    if (!r.ok) throw new Error(`${method} ${path}: ${value?.error} ${value?.message}`)
    return value
  }
  const on = (method, path, body) => ask(method, `/session/${session}${path}`, body)
  const js = (body) => on('POST', '/execute/sync', { script: body, args: [] })
  async function click(expr) {
    const e = await until(() => js(`const e = ${expr}; return e && e.getBoundingClientRect().width ? e : null`))
    if (!e) throw new Error(`nothing to click: ${expr}`)
    await on('POST', `/element/${e[ELEMENT]}/click`, {})
  }
  const press = (keys) => on('POST', '/actions', { actions: [{ type: 'key', id: 'keys', actions: keys }] })
  const both = (k) => [{ type: 'keyDown', value: k }, { type: 'keyUp', value: k }]
  const key = (k, held) => press(held ? [{ type: 'keyDown', value: MOD[held] }, ...both(KEYS[k] ?? k), { type: 'keyUp', value: MOD[held] }] : both(KEYS[k] ?? k))
  function stop() { driver?.kill('SIGKILL'); driver = session = undefined }
  const self = {
    ext: '.AppImage',
    file: app,
    ...page({ js, click, key, insert: (text) => press([...text].flatMap(both)) }),
    // Beside and then over, as the file may be one that runs.
    install(file) { mkdirSync(dirname(app), { recursive: true }); copyFileSync(file, app + '.new'); chmodSync(app + '.new', 0o755); renameSync(app + '.new', app) },
    version: () => execFileSync(app, ['version']).toString().trim(),
    // An AppImage also shows as the process that serves its files, whose program is the AppImage itself.
    running: () => windows(execFileSync('ps', ['-axo', 'pid=,command=']).toString(), (id) => { try { return basename(readlinkSync(`/proc/${id}/exe`)).replace(' (deleted)', '') === name } catch { return false } }),
    async start(root) {
      stop()
      driver = spawn('WebKitWebDriver', [`--port=${PORT}`, '--host=127.0.0.1'], { stdio: 'inherit', env: { ...process.env, TAURI_WEBVIEW_AUTOMATION: 'true' } })
      if (!(await until(async () => (await ask('GET', '/status')).ready, 20000))) throw new Error('WebKitWebDriver did not start')
      session = (await ask('POST', '/session', { capabilities: { alwaysMatch: { 'webkitgtk:browserOptions': { binary: app, args: ['-root', root] } } } })).sessionId
      if (!(await until(() => js(`return document.querySelectorAll('[role=treeitem]').length > 0`), 60000))) throw new Error('the window did not open')
    },
    // The driver only knows windows it started, so the one that started itself is closed and opened again.
    async attach(root) {
      for (const p of self.running()) process.kill(p.id)
      await until(() => !self.running().length)
      await self.start(root)
    },
    shot: async (file) => writeFileSync(file, Buffer.from(await on('GET', '/screenshot'), 'base64')),
    leftovers: () => [tmpdir(), join(homedir(), '.cache'), dirname(app)].flatMap((d) => { try { return readdirSync(d) } catch { return [] } }).filter((n) => n.startsWith('tauri_')).join(', '),
    close: () => { stop() },
  }
  return self
}
