// The installed Windows app over DevTools: the machine's policy must give it --remote-debugging-port=9333 (see the workflow).
import { execFileSync, spawn } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { page, until } from './util.mjs'

const PORT = 9333
const ps = (c) => execFileSync('powershell', ['-NoProfile', '-Command', c]).toString().trim()

export default ({ name, product }) => {
  const exe = join(process.env.LOCALAPPDATA, product, name + '.exe')
  let ws, send
  const js = async (body) => (await send('Runtime.evaluate', { expression: `(async () => { ${body} })()`, awaitPromise: true, returnByValue: true })).result?.result?.value
  async function click(expr) {
    const p = await until(() => js(`const e = ${expr}; if (!e) return; const r = e.getBoundingClientRect(); return r.width && [r.x + r.width / 2, r.y + r.height / 2]`))
    if (!p) throw new Error(`nothing to click: ${expr}`)
    for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x: p[0], y: p[1], ...(type === 'mouseMoved' ? {} : { button: 'left', clickCount: 1 }) })
  }
  const KEYS = { k: ['KeyK', 75], Enter: ['Enter', 13], '`': ['Backquote', 192] }
  async function key(k, held) {
    const [code, windowsVirtualKeyCode] = KEYS[k]
    for (const type of ['rawKeyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key: k, code, modifiers: held ? 2 : 0, windowsVirtualKeyCode })
  }
  const self = {
    ext: '.exe',
    ...page({ js, click, key, insert: (text) => send('Input.insertText', { text }) }),
    install: (file) => { if (ps(`(Start-Process '${file}' -ArgumentList '/S' -PassThru -Wait).ExitCode`) !== '0') throw new Error('the installer failed') },
    version: () => ps(`(Get-Item '${exe}').VersionInfo.ProductVersion`).split('.').slice(0, 3).join('.'),
    running: () => JSON.parse(ps(`ConvertTo-Json -Compress @(Get-CimInstance Win32_Process -Filter "Name='${name}.exe'" | Where-Object { $_.CommandLine -notmatch ' mcp' } | Select-Object ProcessId,CommandLine)`) || '[]').map((p) => ({ id: p.ProcessId, command: p.CommandLine })),
    async start(root) { spawn(exe, ['-root', root], { stdio: 'ignore', detached: true }).unref(); await self.attach() },
    async attach() {
      ws?.close()
      const target = await until(async () => (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((t) => t.type === 'page' && t.url.includes('tauri.localhost')), 90000)
      if (!target) throw new Error('the window did not open')
      ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((r) => ws.addEventListener('open', r))
      const pending = new Map(); let id = 0
      ws.addEventListener('message', (m) => { const d = JSON.parse(m.data); pending.get(d.id)?.(d); pending.delete(d.id) })
      send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })) })
      await until(() => js(`return document.querySelectorAll('[role=treeitem]').length > 0`), 20000)
    },
    shot: async (file) => writeFileSync(file, Buffer.from((await send('Page.captureScreenshot')).result.data, 'base64')),
    // What the system itself says is installed.
    leftovers: (to) => { const v = ps(`(Get-ItemProperty HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${product}).DisplayVersion`); return v === to ? '' : `Windows lists ${v}` },
    close: () => { ws?.close() },
  }
  return self
}
