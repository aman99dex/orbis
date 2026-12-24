// The talk in the real Windows app: two real windows, what the second one may do, and closing.
// Everything happens in a temporary folder. Build as for live-check.mjs, then:
//
//   node scripts/live-presenting.mjs path/to/orbis.exe [screenshot-prefix]
import { spawn } from 'node:child_process'
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'

const [exe, out = join(tmpdir(), 'orbis-talk')] = process.argv.slice(2)
const PORT = +(process.env.LIVE_PORT ?? 9300 + (process.pid % 600))
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
let fails = 0
const check = (name, ok, extra = '') => { if (!ok) fails++; console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${extra !== '' ? `  (${extra})` : ''}`) }
async function until(f, ms = 8000) {
  for (const end = Date.now() + ms; ;) {
    try { const v = await f(); if (v) return v } catch {}
    if (Date.now() > end) return false
    await sleep(100)
  }
}

const base = mkdtempSync(join(tmpdir(), 'orbis-talk-')), root = join(base, 'Talk')
mkdirSync(join(root, 'notes'), { recursive: true })
writeFileSync(join(root, 'notes/dot.png'), Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64'))
const note = '# Talk\n\nNote: say hello\n\n---\n\n![dot](dot.png)\n\n---\n\n## End\n'
writeFileSync(join(root, 'notes/talk.md'), note)

const app = spawn(exe, ['-root', root], { env: { ...process.env, ORBIS_ROOT: '', WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT} --remote-allow-origins=*` }, stdio: ['ignore', 'ignore', 'inherit'] })
const exited = new Promise((r) => app.on('exit', r))
const targets = async () => (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).filter((t) => t.type === 'page' && t.url.includes('tauri.localhost'))
const errors = []
async function attach(target) {
  const ws = new WebSocket(target.webSocketDebuggerUrl)
  await new Promise((r) => ws.addEventListener('open', r))
  const pending = new Map(); let id = 0
  ws.addEventListener('message', (m) => {
    const d = JSON.parse(m.data)
    if (d.method === 'Runtime.exceptionThrown') errors.push(d.params.exceptionDetails.exception?.description ?? d.params.exceptionDetails.text)
    pending.get(d.id)?.(d); pending.delete(d.id)
  })
  const send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })) })
  await send('Runtime.enable'); await send('Page.enable')
  const js = async (body) => (await send('Runtime.evaluate', { expression: `(async () => { ${body} })()`, awaitPromise: true, returnByValue: true })).result?.result?.value
  const key = async (k, modifiers = 0, vk = k.toUpperCase().charCodeAt(0)) => {
    for (const type of ['rawKeyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key: k, code: k.length === 1 ? `Key${k.toUpperCase()}` : k, modifiers, windowsVirtualKeyCode: vk })
    await sleep(400)
  }
  const click = async (sel) => {
    const [x, y] = await until(() => js(`const r = document.querySelector(${JSON.stringify(sel)})?.getBoundingClientRect(); return r && [r.x + r.width / 2, r.y + r.height / 2]`))
    for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 })
    await sleep(400)
  }
  const shot = async (n) => writeFileSync(`${out}-${n}.png`, Buffer.from((await send('Page.captureScreenshot')).result.data, 'base64'))
  return { send, js, key, click, shot }
}

const dog = setTimeout(() => { console.log('FAIL  timed out'); app.kill(); process.exit(1) }, 90_000)
try {
  const main = await attach(await until(async () => (await targets())[0], 20000))
  await until(() => main.js(`return document.querySelector('[role=tree]')?.innerText.includes('Talk')`), 15000)
  await main.key('k', 2); await main.send('Input.insertText', { text: 'Talk' }); await sleep(600); await main.key('Enter', 0, 13)
  await until(() => main.js(`return document.querySelector('.crumb')?.dataset.path === 'notes/talk.md'`))
  await main.key('F5', 0, 116)
  const count = () => main.js(`return document.querySelector('.deck .count')?.textContent`)
  check('the talk starts', await until(async () => (await count()) === '1 / 3'), await count())
  const screens = await main.js(`return screen.isExtended`)
  if (!screens) {
    await main.key('s')
    check('S with one screen shows notes, no window', (await main.js(`return document.querySelector('.deck .notes')?.innerText.includes('say hello')`)) && (await targets()).length === 1)
    await main.key('s')
  }
  await main.key('S', 8)
  const second = await until(async () => (await targets()).length === 2 && (await targets()))
  check('Shift+S opens the presenter window', !!second, second.length)
  const views = await Promise.all((await targets()).map(attach))
  let view
  for (const v of views) if (await v.js(`return !!document.querySelector('main[aria-label="Presenter view"]')`)) view = v
  check('it shows the slide and notes from the main window', await until(() => view.js(`return document.querySelector('.current .slide')?.innerText.includes('Talk') && document.querySelector('.notes .text').innerText.includes('say hello')`)))
  check('its pictures arrive inside the message', await until(() => view.js(`const i = document.querySelector('aside img'); return i?.src.startsWith('data:image/png') && i.naturalWidth === 1`)))
  await view.shot('presenter')
  const refused = await view.js(`const out = []
    for (const [cmd, args] of [['cards', {}], ['open_doc', { path: 'notes/talk.md' }], ['presenter', { open: false, anyway: false }]])
      out.push(await window.__TAURI_INTERNALS__.invoke(cmd, args).then(() => 'ran ' + cmd, () => 'refused'))
    out.push(await fetch('http://vault.localhost/notes/talk.md').then((r) => r.status, () => 'blocked'))
    return out.join()`)
  check('it can call no command and read no vault file', /^refused,refused,refused,(404|blocked)$/.test(refused), refused)
  await view.click('nav .primary')
  check('Next there moves the audience', await until(async () => (await count()) === '2 / 3'), await count())
  await main.key('ArrowRight', 0, 39)
  check('and keys here move it', await until(() => view.js(`return document.querySelector('.count').textContent === '3 / 3'`)))
  await main.key('Escape', 0, 27)
  check('ending the talk closes the presenter window', await until(async () => (await targets()).length === 1))
  check('the note is untouched', readFileSync(join(root, 'notes/talk.md'), 'utf8') === note)

  await main.key('F5', 0, 116); await until(async () => (await count()) === '1 / 3'); await main.key('S', 8)
  await until(async () => (await targets()).length === 2)
  await main.js(`window.__TAURI_INTERNALS__.invoke('plugin:window|close', { label: 'main' })`)
  check('closing the main window ends the app, presenter and all', (await Promise.race([exited, sleep(8000).then(() => 'running')])) === 0)
  check('no errors in either page', errors.length === 0, errors[0] ?? '')
} catch (e) { check('the run finished', false, e.stack) }
clearTimeout(dog); app.kill()
await sleep(500)
try { rmSync(base, { recursive: true, force: true }) } catch {}
console.log(fails ? `${fails} FAILED` : 'ALL PASS')
process.exit(fails ? 1 : 0)
