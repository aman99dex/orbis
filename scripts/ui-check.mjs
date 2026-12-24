// UI check with REAL input (mouse wheel, clicks, keys) over the Chrome DevTools Protocol.
// It exists because a layout bug once made notes unscrollable while screenshots looked fine.
// Runs the app against the in-memory mock (frontend/src/lib/mock.ts), one headless browser per part,
// in parallel. It starts its own dev server and browsers and stops only those.
//
//   node scripts/ui-check.mjs [screenshot-prefix]     # prints PASS/FAIL, exits 1 on failure
//   ONLY=views,links node scripts/ui-check.mjs             # just these parts; JOBS=3 runs three at a time
//   BROWSER_PATH=/path/to/chrome node scripts/ui-check.mjs
import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { tmpdir } from 'node:os'
import { fileURLToPath } from 'node:url'
import { createServer } from 'vite'

const out = process.argv[2] || join(tmpdir(), 'orbis-ui')
mkdirSync(dirname(out), { recursive: true })
const exe = [process.env.BROWSER_PATH,
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Microsoft/Edge/Application/msedge.exe',
  '/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/usr/bin/microsoft-edge', '/usr/bin/google-chrome', '/usr/bin/chromium'].find((p) => p && existsSync(p))
if (!exe) throw new Error('no Edge or Chrome found; set BROWSER_PATH')

// No file watching: an edit to the sources must not reload a page in the middle of a check.
const server = await createServer({
  root: fileURLToPath(new URL('../frontend', import.meta.url)), logLevel: 'error',
  server: { port: 5291, strictPort: false, hmr: false, watch: null },
})
await server.listen()
const url = server.resolvedUrls.local[0]

const browsers = new Set()
async function cleanup() {
  for (const b of browsers) await b.stop()
  await server.close()
}
const watchdog = setTimeout(async () => { console.log('FAIL  timed out after 10 minutes'); await cleanup(); process.exit(1) }, 600_000)

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
let fails = 0

async function launch() {
  const dir = mkdtempSync(join(tmpdir(), 'orbis-edge-'))
  // Without extensions and sync: Edge brings the person's own along, and a tab they open hides this page.
  const child = spawn(exe, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${dir}`,
    '--no-first-run', '--no-default-browser-check', '--enable-unsafe-swiftshader',
    '--disable-extensions', '--disable-sync', 'about:blank'], { stdio: 'ignore' })
  let port
  for (let i = 0; i < 200 && !port; i++) {
    await sleep(100)
    try { port = readFileSync(join(dir, 'DevToolsActivePort'), 'utf8').split('\n')[0] } catch {}
  }
  if (!port) { child.kill(); throw new Error('the browser did not start') }
  const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json()
  const ws = new WebSocket(targets.find((t) => t.type === 'page').webSocketDebuggerUrl)
  await new Promise((r) => ws.addEventListener('open', r))
  let id = 0
  const pending = new Map()
  const errors = []
  ws.addEventListener('message', (m) => {
    const msg = JSON.parse(m.data)
    if (msg.method === 'Runtime.exceptionThrown') errors.push(msg.params.exceptionDetails.exception?.description?.split('\n')[0] ?? msg.params.exceptionDetails.text)
    if (msg.method === 'Page.javascriptDialogOpening') send('Page.handleJavaScriptDialog', { accept: true })
    pending.get(msg.id)?.(msg); pending.delete(msg.id)
  })
  const send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })) })
  const b = {
    send, errors,
    async stop() {
      browsers.delete(b)
      await Promise.race([send('Browser.close'), sleep(1500)])
      ws.close(); child.kill()
      await sleep(300)
      try { rmSync(dir, { recursive: true, force: true }) } catch {}
    },
  }
  browsers.add(b)
  return b
}

async function part(label, checks) {
  const b = await launch()
  const { send } = b
  const check = (name, ok, detail = '') => { console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  - ' + detail : ''}`); if (!ok) fails++ }
  const js = async (expr) => {
    const r = await send('Runtime.evaluate', { expression: `(async () => { ${expr} })()`, awaitPromise: true, returnByValue: true })
    if (r.result?.exceptionDetails) throw new Error(`${expr.slice(0, 90)} -> ${r.result.exceptionDetails.exception?.description?.split('\n')[0]}`)
    return r.result?.result?.value
  }
  const until = async (expr, ms = 4000) => {
    for (let t = 0; t < ms; t += 100) { if (await js(`return !!(${expr})`)) return true; await sleep(100) }
    return false
  }
  const size = async (width, height) => { await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false }); await sleep(250) }
  const wheel = async (x, y, dy = 600, n = 1) => {
    for (let i = 0; i < n; i++) { await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x, y, deltaX: 0, deltaY: dy }); await sleep(120) }
    await sleep(300)
  }
  const click = async ([x, y], button = 'left', modifiers = 0) => {
    for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x, y, button, clickCount: 1, modifiers })
    await sleep(400)
  }
  const VK = { Enter: 13, Escape: 27, Tab: 9, F2: 113, F5: 116, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, End: 35, Home: 36, Delete: 46 }
  const key = async (k, mods = 0) => {
    const code = k.length === 1 ? `Key${k.toUpperCase()}` : k
    const vk = VK[k] ?? k.toUpperCase().charCodeAt(0)
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, modifiers: mods, windowsVirtualKeyCode: vk, text: k === 'Enter' ? '\r' : undefined })
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, modifiers: mods, windowsVirtualKeyCode: vk })
    await sleep(300)
  }
  const type = (text) => send('Input.insertText', { text })
  const shot = async (name) => { const s = await send('Page.captureScreenshot', { format: 'png' }); writeFileSync(`${out}-${name}.png`, Buffer.from(s.result.data, 'base64')); return s.result.data }
  /** Centre of the element an expression evaluates to, scrolled into view. */
  const posOf = async (expr) => {
    if (!(await until(expr))) throw new Error(`not found: ${expr}`)
    return js(`const e = ${expr}; e.scrollIntoView({ block: 'nearest' }); const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + Math.min(r.height / 2, 300)]`)
  }
  const at = (sel) => posOf(`document.querySelector(${JSON.stringify(sel)})`)
  const byText = (sel, text) => posOf(`[...document.querySelectorAll(${JSON.stringify(sel)})].find(e => e.textContent.trim() === ${JSON.stringify(text)})`)
  const button = (text) => byText('button', text)
  const menuItem = (text) => byText('[role^="menuitem"]', text)
  const crumb = () => js(`return document.querySelector('.crumb')?.dataset.path ?? ''`)
  const disk = (p) => js(`return window.__mock.read(${JSON.stringify(p)})`)
  const agentWrites = (p, body) => js(`window.__mock.write(${JSON.stringify(p)}, ${JSON.stringify(body)})`)
  /** The tree only renders what is visible, so scroll it until the row shows up. */
  const row = (name) => `await (async () => {
    const t = document.querySelector('.tree'), find = () => [...t.querySelectorAll('.row')].find(r => r.querySelector('.name')?.textContent === ${JSON.stringify(name)})
    for (const wait of [30, 150]) for (let y = 0; !find() && y <= t.scrollHeight; y += 200) { t.scrollTop = y; await new Promise(r => setTimeout(r, wait)) }
    return find()
  })()`
  const openItem = async (name) => {
    if (!(await js(`const r = ${row(name)}; r?.click(); return !!r`))) throw new Error(`no tree row "${name}"`)
    await sleep(500)
  }
  const editorText = () => js(`return [...document.querySelectorAll('.cm-line')].map(l => l.textContent).join(' | ')`)
  const hasConflict = () => js(`return !!document.querySelector('.conflict')`)
  const edit = async (name) => {
    await openItem(name)
    if (!(await js(`return !!document.querySelector('.cm-content')`))) await click(await button('Edit'))
    await click(await at('.cm-line:last-child'))
  }
  /** Scrolls the area under `sel` with the wheel and reports whether `last` ends up visible. */
  const wheelToEnd = async (sel, last, n = 10, dy = 1500) => {
    const [x, y] = await at(sel)
    await js(`document.querySelector(${JSON.stringify(sel)}).scrollTop = 0`)
    await wheel(x, y, dy, n)
    return js(`const e = ${last}; if (!e) return false; const r = e.getBoundingClientRect(); return r.height > 0 && r.top >= 0 && r.bottom <= innerHeight + 1`)
  }

  const load = async () => {
    await send('Page.navigate', { url })
    if (!(await until(`document.querySelector('.tree .row')`, 60000))) throw new Error('the app did not load: ' + b.errors.join('; '))
    await sleep(300)
  }
  try {
    await send('Runtime.enable'); await send('Page.enable')
    await size(1320, 840)
    await load()
    await checks({ b, send, check, js, until, size, wheel, click, key, type, shot, posOf, at, byText, button, menuItem, crumb, disk, agentWrites, row, openItem, editorText, hasConflict, edit, wheelToEnd, load })
    check(`${label}: no uncaught errors`, b.errors.length === 0, b.errors.slice(0, 3).join(' | '))
  } catch (e) {
    check(`${label} stopped early`, false, e.message)
    await shot(`failed-${label}`)
  }
  await b.stop()
}

async function scrolling({ send, check, js, until, size, wheel, click, key, type, shot, at, button, crumb, row, openItem, posOf, wheelToEnd, load }) {
  const lastRow = `[...document.querySelectorAll('.tree .row .name')].find(n => n.textContent === 'blank.pdf')`
  check('sidebar scrolls with the mouse wheel to its very end', await wheelToEnd('.tree', lastRow, 10, 3000),
    `scrollTop=${await js(`return document.querySelector('.tree').scrollTop`)}`)

  await openItem('Long handbook')
  const lastPara = `[...document.querySelectorAll('.prose p')].pop()`
  check('long note scrolls with the mouse wheel to the last paragraph', await wheelToEnd('.stage', lastPara, 14, 1200))
  await shot('long-note-scrolled')

  // A real click on a link in the note navigates.
  await js(`const a = [...document.querySelectorAll('.prose a')].find(a => a.textContent.includes('architecture page')); a.scrollIntoView({ block: 'center' })`); await sleep(300)
  await click(await posOf(`[...document.querySelectorAll('.prose a')].find(a => a.textContent.includes('architecture page'))`))
  check('clicking a note link opens the target', (await crumb()) === 'pages/architecture.html', await crumb())
  await openItem('Long handbook')
  await click(await posOf(`document.querySelector('.prose a.wiki')`))
  check('clicking a [[wikilink]] opens the target', (await crumb()) === 'notes/auth-decision.md', await crumb())

  // A long HTML page scrolls inside its frame.
  await openItem('Long report'); await sleep(1000)
  check('it fills its area exactly', await js(`const w = (s) => document.querySelector(s).getBoundingClientRect().width; return Math.abs(w('.stage iframe') - w('.stage')) < 2`))
  let [x, y] = await at('.stage')
  const before = await shot('html-before')
  await wheel(x, y, 800, 4)
  check('long HTML page scrolls with the mouse wheel', before !== (await shot('html-after')))

  await openItem('Long handbook')
  await click(await button('Edit'))
  await js(`document.querySelector('.cm-scroller').scrollTop = 0`)
  ;[x, y] = await at('.cm-scroller')
  await wheel(x, y, 1200, 8)
  const st = await js(`return document.querySelector('.cm-scroller').scrollTop`)
  check('editor scrolls with the mouse wheel', st > 1000, `scrollTop=${st}`)
  await click([x, y])
  await type('TYPED-BY-TEST ')
  check('typing in the editor autosaves', await until(`document.querySelector('.wrap .status span:last-child')?.textContent === 'Saved' && window.__mock.read('notes/long-handbook.md').includes('TYPED-BY-TEST')`))
  await shot('editor')

  await click(await button('Read'))
  await size(1320, 480)
  const bin = `[...document.querySelectorAll('aside[aria-label="Card"] button')].find(b => b.textContent.trim() === 'Move to recycle bin')`
  check('info panel scrolls to its very end in a short window', await wheelToEnd('aside[aria-label="Card"]', bin, 6, 800))
  await shot('short-window')

  // Home, with enough agent changes to overflow.
  await size(1320, 560)
  await js(`for (let i = 100; i < 130; i++) window.__mock.agent('notes/note-' + i + '.md', '# Note ' + i + '\\nchanged\\n')`)
  await click(await button('Home'))
  const homeEnd = await wheelToEnd('.homepage', `[...document.querySelectorAll('.homepage .item')].pop()`, 10, 1200)
  check('home scrolls with the mouse wheel to its very end', homeEnd, await js(`const h = document.querySelector('.homepage'), r = [...h.querySelectorAll('.item')].pop().getBoundingClientRect(); return [h.scrollTop, h.scrollHeight, h.clientHeight, r.top, r.bottom, innerHeight, h.querySelectorAll('.item').length].map(Math.round).join()`))

  // 10,000 files: only the visible rows exist, and the wheel still reaches the end.
  await size(1320, 840)
  const ms = await js(`const t0 = performance.now(); for (let i = 0; i < 10000; i++) window.__mock.write('pages/bulk/f' + i + '.html', '<title>Bulk ' + i + '</title>', true)
    window.__mock.write('pages/bulk/zz.html', '<title>Zz</title>'); while (!document.querySelector('.tree > div').offsetHeight || document.querySelector('.tree > div').offsetHeight < 300000) await new Promise(r => setTimeout(r, 100))
    return Math.round(performance.now() - t0)`)
  const rows = await js(`return document.querySelectorAll('.tree .row').length`)
  check('10,000 files: only visible rows are rendered', rows < 80, `${rows} rows, list updated in ${ms} ms`)
  check('10,000 files: the wheel reaches the end', await wheelToEnd('.tree', lastRow, 8, 100000))

  // Usable at the smallest window.
  await size(720, 480)
  await load()
  await openItem('Long handbook')
  const small = await js(`const d = document.documentElement, t = document.querySelector('.tools').getBoundingClientRect(); return d.scrollWidth <= 720 && d.scrollHeight <= 480 && t.right <= 720 && [...document.querySelectorAll('.tools button')].every(b => b.getBoundingClientRect().right <= 720)`)
  check('720x480: nothing is pushed off screen', small)
  check('720x480: the note scrolls to its end', await wheelToEnd('.stage', `[...document.querySelectorAll('.prose p')].pop()`, 16, 1200))
  await js(`document.querySelector('.stage').scrollTop = 0`)
  await shot('small-note')
  await click(await button('Home'))
  await shot('small-home')
}

async function views({ send, check, js, until, click, key, type, shot, at, button, crumb, openItem, load }) {
  await key('k', 2)
  check('Ctrl+K opens the palette with the input focused', await until(`document.activeElement?.getAttribute('role') === 'combobox'`))
  await type('validate tokens'); await key('Enter'); await sleep(400)
  check('Enter in the palette opens the top file', (await crumb()) === 'notes/auth-decision.md', await crumb())
  await key('k', 2); await type('new note'); await key('ArrowDown'); await key('ArrowUp'); await key('Escape')
  check('Esc closes the palette', await js(`return !document.querySelector('dialog[open]')`))

  await openItem('Long handbook')
  await key('F5'); await sleep(400)
  const c1 = await js(`return document.querySelector('.count')?.textContent`)
  await key('ArrowRight')
  const c2 = await js(`return document.querySelector('.count')?.textContent`)
  check('slides open with F5 and advance with the arrow', !!c1 && c1 !== c2, `${c1} to ${c2}`)
  await key('Escape')
  check('Esc leaves slides', await js(`return !document.querySelector('.deck')`))

  await key('g', 2); await sleep(1200)
  await shot('orbit')
  check('Ctrl+G opens connections', await js(`return !!document.querySelector('.graph canvas')`))
  await key('g', 2)

  // Connect an agent: the same program and folder in each format.
  await key('k', 2); await type('connect an agent'); await key('Enter')
  const cmd = await js(`return document.querySelector('.connect pre')?.textContent`)
  await click(await button('Claude Desktop'))
  const json = await js(`try { return JSON.parse(document.querySelector('.connect pre').textContent).mcpServers.orbis } catch { return null }`)
  await click(await button('Codex'))
  const toml = await js(`return document.querySelector('.connect pre').textContent`)
  check('connect dialog gives the command, JSON and TOML', cmd?.includes('mcp add') && json?.command.endsWith('orbis.exe') && json.args[2].endsWith('Orbis') && toml.startsWith('[mcp_servers.orbis]'))
  await key('Escape')

  // Theme from the settings menu, remembered.
  await click(await at('.gear'))
  await click(await button('Dark'))
  check('theme can be set to dark', (await js(`return document.documentElement.dataset.theme`)) === 'dark')

  // The pdf.js viewer used on Linux draws pages.
  const ua = await js(`return navigator.userAgent`)
  await send('Emulation.setUserAgentOverride', { userAgent: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15' })
  await load() // the viewer reads it when it mounts
  await openItem('blank.pdf')
  check('Linux PDF viewer renders pages', await until(`document.querySelectorAll('.pdf .page').length === 3 && document.querySelector('.pdf canvas')`, 8000))
  check('Linux keeps native window decorations', await js(`return !document.querySelector('[aria-label="Close window"]')`))
  await send('Emulation.setUserAgentOverride', { userAgent: ua })

  // Without WebGL the connections are a list.
  await load()
  await openItem('Long handbook')
  await js(`const g = HTMLCanvasElement.prototype.getContext; HTMLCanvasElement.prototype.getContext = function (t, ...a) { return String(t).startsWith('webgl') ? null : g.call(this, t, ...a) }`)
  await key('g', 2); await sleep(800)
  check('no WebGL: neighbours are listed', await js(`return document.querySelector('.plain')?.textContent.includes('Validate tokens')`))
}

async function safety({ check, js, until, click, key, type, shot, at, byText, button, crumb, disk, agentWrites, row, openItem, editorText, hasConflict, edit, posOf }) {
  const treeRow = async (name) => posOf(`[...document.querySelectorAll('.tree .row')].find(r => r.querySelector('.name')?.textContent === ${JSON.stringify(name)})`)
  await edit('Validate tokens at the edge')
  await type('LAST-WORDS')
  await js(`const r = ${row('Long report')}; r.scrollIntoView({ block: 'nearest' })`)
  await click(await treeRow('Long report'))
  check('text typed right before switching files is saved', (await disk('notes/auth-decision.md')).includes('LAST-WORDS') && (await crumb()) === 'pages/long-report.html')

  await edit('Note 7')
  await type('FIRST '); await sleep(750); await type('SECOND'); await sleep(1500)
  check('typing during a save saves both, with no false conflict', (await disk('notes/note-7.md')).includes('FIRST SECOND') && !(await hasConflict()))

  await edit('Note 8')
  await click(await posOf(`[...document.querySelectorAll('.cm-line')].find(l => l.textContent.endsWith('Note 8'))`))
  await key('End')
  await agentWrites('notes/note-8.md', (await disk('notes/note-8.md')) + 'FROM-AGENT\n'); await sleep(800)
  check('an outside change appears in the open editor', (await editorText()).includes('FROM-AGENT') && !(await hasConflict()))
  await type(' HERE'); await sleep(1500)
  const st = await disk('notes/note-8.md')
  check('the cursor stays where it was', st.includes('# Note 8 HERE\n') && st.includes('FROM-AGENT'))

  await edit('Note 9')
  await type('MINE')
  await agentWrites('notes/note-9.md', '---\ntitle: Note 9\n---\nTHEIRS\n'); await sleep(1500)
  check('a conflict shows the choice', await hasConflict())
  check('a conflict loses nothing', (await disk('notes/note-9.md')).includes('THEIRS') && (await editorText()).includes('MINE'))
  await shot('conflict')
  await openItem('Note 10')
  check('a conflict cannot be switched away from', (await crumb()) === 'notes/note-9.md')
  await click(await button('Home'))
  check('a conflict cannot be left for Home', (await crumb()) === 'notes/note-9.md')
  await key('w', 2)
  check('a conflict tab cannot be closed', (await crumb()) === 'notes/note-9.md')
  await click(await button('Keep mine')); await sleep(600)
  check('Keep mine saves my text', (await disk('notes/note-9.md')).includes('MINE') && !(await hasConflict()))
  await type(' AGAIN')
  await agentWrites('notes/note-9.md', '---\ntitle: Note 9\n---\nTHEIRS-2\n'); await sleep(1200)
  await click(await button('Load theirs')); await sleep(600)
  check('Load theirs shows their text', (await editorText()).includes('THEIRS-2') && !(await hasConflict()))
  await click(await at('.cm-line'))
  await key('z', 2); await sleep(1500)
  check('Ctrl+Z after Load theirs brings mine back', (await editorText()).includes('MINE AGAIN'))

  await click(await button('Read')); await sleep(600)
  const n = await js(`return document.querySelectorAll('.version').length`)
  await click(await posOf(`[...document.querySelectorAll('.version button')].pop()`)); await sleep(600)
  check('a version can be restored', n > 0 && !(await disk('notes/note-9.md')).includes('MINE'), `${n} versions`)

  await edit('Note 11')
  await type('ORPHAN')
  await js(`window.__mock.remove('notes/note-11.md')`); await sleep(1500)
  const warned = await js(`return document.querySelector('.error')?.textContent.includes('removed on disk')`)
  await openItem('Note 12'); await openItem('Note 12')
  check('a file removed while dirty warns, then lets you leave', warned && (await crumb()) === 'notes/note-12.md', await crumb())
}

async function creating({ send, check, js, until, size, click, key, type, shot, at, byText, button, menuItem, crumb, disk, row, openItem, posOf, load }) {
  const tabs = () => js(`return [...document.querySelectorAll('[role="tab"]')].map(t => t.textContent.trim())`)
  const newMenu = async (item) => { await click(await at('.new')); await click(await menuItem(item)) }

  await newMenu('Note')
  const made = await crumb()
  check('New > Note opens straight in the editor', made.startsWith('notes/') && (await js(`return !!document.activeElement.closest('.cm-editor')`)), made)
  await click(await at('.cm-line:last-child')); await type('BODY-OF-NEW-NOTE')
  check('text in a new note is on disk', await until(`window.__mock.read(${JSON.stringify(made)}).includes('BODY-OF-NEW-NOTE')`))

  // A folder, then a note inside it.
  await newMenu('Folder')
  await until(`document.activeElement?.matches('.tree input')`)
  await type('Projects'); await key('Enter'); await sleep(300)
  check('New > Folder creates it and it shows while empty', await js(`return !!(${row('Projects')})`))
  await newMenu('Note')
  const inside = await crumb()
  check('a new note goes into the selected folder', inside.startsWith('Projects/'), inside)
  await click(await at('.cm-line:last-child')); await type('INSIDE-FOLDER')
  check('text in the folder note is on disk', await until(`window.__mock.read(${JSON.stringify(inside)}).includes('INSIDE-FOLDER')`))

  // Rename with F2, typing right before it.
  await type(' UNSAVED-BEFORE-RENAME')
  await js(`document.querySelector('.tree').focus()`)
  await key('F2')
  await until(`document.activeElement?.matches('.tree input')`)
  await type('Kickoff'); await key('Enter'); await sleep(900)
  const renamed = await disk('Projects/Kickoff.md')
  check('F2 renames the file and keeps the text', renamed?.includes('UNSAVED-BEFORE-RENAME') && /^(title: |# )Kickoff\r?$/m.test(renamed) && (await disk(inside)) === undefined && (await crumb()) === 'Projects/Kickoff.md', await crumb())

  // Tabs: plain click reuses, Ctrl+click and middle click add.
  const before = (await tabs()).length
  await openItem('Validate tokens at the edge')
  check('opening from the tree reuses the active tab', (await tabs()).length === before, (await tabs()).join(', '))
  await js(`const r = ${row('Note 20')}; r.scrollIntoView({ block: 'nearest' })`)
  const note20 = await posOf(`[...document.querySelectorAll('.tree .row')].find(r => r.querySelector('.name')?.textContent === 'Note 20')`)
  await click(note20, 'left', 2)
  check('Ctrl+click opens a new tab', (await tabs()).length === before + 1 && (await crumb()) === 'notes/note-20.md')
  await click(await at('.tools button'))
  if (!(await js(`return !!document.querySelector('.cm-content')`))) await click(await button('Edit'))
  await click(await at('.cm-line:last-child')); await type('TAB-TEXT')
  await key('Tab', 2)
  check('Ctrl+Tab cycles tabs', (await crumb()) !== 'notes/note-20.md')
  check('switching tabs keeps unsaved text', (await disk('notes/note-20.md')).includes('TAB-TEXT'))
  await click(await byText('[role="tab"]', 'Note 20'))
  check('and shows it again in its tab', await until(`[...document.querySelectorAll('.cm-line, .prose')].some(l => l.textContent.includes('TAB-TEXT'))`))
  await key('w', 2)
  check('Ctrl+W closes the tab', (await tabs()).length === before && (await crumb()) !== 'notes/note-20.md')
  const open_ = await tabs()
  await load()
  await until(`document.querySelectorAll('[role="tab"]').length === ${open_.length}`)
  check('tabs are remembered for this folder', (await tabs()).length === open_.length, (await tabs()).join(', '))

  // The row menu.
  await js(`const r = ${row('Note 21')}; r.scrollIntoView({ block: 'nearest' })`)
  await click(await posOf(`[...document.querySelectorAll('.tree .row')].find(r => r.querySelector('.name')?.textContent === 'Note 21')`), 'right')
  const items = await js(`return [...document.querySelectorAll('[role="menu"] [role="menuitem"]')].map(b => b.textContent.trim())`)
  check('right click offers the file actions', ['Rename', 'New note here', 'New folder here', 'Move to recycle bin'].every((i) => items.includes(i)) && items.some((i) => i.startsWith('Show in')), items.join(', '))
  await click(await menuItem('Move to recycle bin'))
  check('Move to recycle bin removes the file', (await disk('notes/note-21.md')) === undefined)

  // An agent changes a note: it shows on Home and Undo puts it back.
  await load()
  const original = await disk('notes/auth-decision.md')
  await js(`window.__mock.agent('notes/auth-decision.md', ${JSON.stringify(original + '\nAGENT-LINE\n')})`)
  await click(await byText('[role="tab"]', 'Home'))
  check('an agent change shows on Home', await until(`[...document.querySelectorAll('.homepage .change')].some(e => e.textContent.includes('Claude Code'))`))
  check('and as a dot in the tree', await js(`return !!(${row('Validate tokens at the edge')})?.querySelector('.a')`))
  await click(await posOf(`document.querySelector('.homepage .change')`))
  await click(await button('Undo'))
  check('Undo restores the file', await until(`window.__mock.read('notes/auth-decision.md') === ${JSON.stringify(original)}`))
  await click(await byText('[role="tab"]', 'Home'))
  check('and it leaves the Home list', await until(`!document.querySelector('.homepage .change')`))
}

async function screens({ send, check, js, until, size, click, shot, at, button, openItem, load }) {
  for (const theme of ['light', 'dark']) {
    await js(`localStorage.clear(); localStorage.setItem('orbis-theme', '${theme}')`)
    await load()
    await js(`window.__mock.write('notes/launch-plan.md', ${JSON.stringify('---\ntitle: Launch plan\nsummary: What has to be true before Orbis ships on all three systems.\ntags: launch, release\n---\n# Launch plan\n\nOrbis goes out on Windows, Mac and Linux on the same day. See [the architecture](../pages/architecture.html).\n\n## Before launch\n\n- [x] Windows installer tested on a clean laptop\n- [ ] Someone with a Mac clicks through every screen\n\n## Who does what\n\n| Part | Owner | Ready |\n| --- | --- | --- |\n| Installers | Sam | Yes |\n')})
      window.__mock.agent('notes/launch-plan.md', window.__mock.read('notes/launch-plan.md') + '\\nThe Linux build opens correctly on Ubuntu 22.04.\\n')`)
    await sleep(500)
    await shot(`home-${theme}`)
    await openItem('Launch plan'); await sleep(500)
    await shot(`note-${theme}`)
    // Text on each surface needs at least 4.5:1.
    const low = await js(`
      const lum = (c) => { const [r, g, b] = c.match(/[\\d.]+/g).map(Number).map(v => { v /= 255; return v <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4 }); return .2126 * r + .7152 * g + .0722 * b }
      const probe = document.body.appendChild(document.createElement('i'))
      const rgb = (v) => { probe.style.color = 'var(' + v + ')'; return getComputedStyle(probe).color }
      const bad = []
      for (const [fg, bgs] of [['--ink', ['--sheet', '--sheet-2', '--chrome', '--chrome-3']], ['--ink-2', ['--sheet', '--sheet-2', '--chrome', '--chrome-3']], ['--ink-3', ['--sheet']], ['--agent', ['--sheet', '--agent-soft', '--sheet-2']], ['--btn-ink', ['--btn']], ['--danger', ['--sheet']]])
        for (const bg of bgs) { const a = lum(rgb(fg)), b = lum(rgb(bg)), r = (Math.max(a, b) + .05) / (Math.min(a, b) + .05); if (r < 4.5) bad.push(fg + ' on ' + bg + ' ' + r.toFixed(2)) }
      probe.remove(); return bad.join(', ')`)
    check(`${theme}: text contrast is at least 4.5:1`, !low, low)
  }
  await click(await at('.new')); await shot('new-menu')
  await click(await at('.folder')); await shot('folder-menu')
}

async function links({ send, check, js, until, size, click, key, type, shot, at, button, crumb, disk, row, openItem, posOf, load }) {
  const open = async (name) => { await key('k', 2); await type(name); await sleep(300); await key('Enter'); await sleep(500) }
  const link = (text) => posOf(`[...document.querySelectorAll('.prose a')].find(a => a.textContent === ${JSON.stringify(text)})`)
  await js(`const m = window.__mock
    m.write('work/Plan.md', '# Plan\\n\\n' + 'filler\\n\\n'.repeat(60) + '## Far down\\n\\nend\\n')
    m.write('art/cat.svg', '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"/>')
    m.write('work/hub.md', '---\\n---\\n# Zulu hub\\n\\n![[cat.svg]]\\n\\n| a |\\n|---|\\n| [[Plan\\\\|in table]] |\\n\\n[[work/Plan#Far down|to heading]] and [[Brand new]]\\n\\n\\x60\\x60\\x60bash\\n[[ -f x ]]\\n\\x60\\x60\\x60\\n')
    m.write('work/rule.md', '---\\n\\nYankee intro stays.\\n\\n---\\n\\nafter\\n')`)
  await sleep(400)
  await open('Zulu hub')
  check('code keeps its double brackets', await js(`return document.querySelector('.prose pre').textContent.includes('[[ -f x ]]')`))
  check('an ![[image]] is found by name and shown', await until(`document.querySelector('.prose img[data-embed]')?.src.startsWith('data:')`))
  await click(await link('in table'))
  check('[[note\\|alias]] in a table opens the note', (await crumb()) === 'work/Plan.md', await crumb())
  await open('Zulu hub')
  await click(await link('to heading'))
  check('[[folder/name#heading]] opens and scrolls there', (await crumb()) === 'work/Plan.md' && await until(`(() => { const r = document.getElementById('h-far-down')?.getBoundingClientRect(); return r && r.top > 0 && r.bottom < innerHeight })()`))
  await open('Zulu hub')
  await click(await link('Brand new'))
  await click(await button('Create it'))
  check('a missing link can be created beside the note', (await disk('work/Brand new.md')) !== undefined && (await crumb()) === 'work/Brand new.md', await crumb())
  await open('rule')
  await click(await button('Read')) // a new note leaves the editor on
  check('a note opening with a rule shows all its text', await js(`return document.querySelector('.prose').textContent.includes('Yankee intro stays')`))

  // The info panel keeps what is being typed when an agent writes the file.
  await open('Zulu hub')
  await click(await at('#card-project')); await type('half typed')
  await js(`window.__mock.write('work/hub.md', window.__mock.read('work/hub.md') + '\\nmore\\n')`); await sleep(600)
  check('a reload keeps unsaved fields', (await js(`return document.querySelector('#card-project').value`)) === 'half typed')
  await open('rule')
  check('another file resets them', (await js(`return document.querySelector('#card-project').value`)) === '')

  // Shortcuts on a Mac: Ctrl+K is the editor's, Command+K opens the palette.
  const ua = await js(`return navigator.userAgent`)
  await send('Emulation.setUserAgentOverride', { userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15' })
  await load()
  await key('k', 2)
  const ctrl = await js(`return !!document.querySelector('dialog[open]')`)
  await key('k', 4)
  check('on a Mac only Command drives the app', !ctrl && await js(`return !!document.querySelector('dialog[open]')`))
  await key('Escape')
  await send('Emulation.setUserAgentOverride', { userAgent: ua })
}

// Every ring, and so every node, sits between the heading and the control bar.
async function orbit({ send, check, js, until, size, key, type, shot, load }) {
  for (const [w, h] of [[1320, 840], [720, 480]]) for (const n of [1, 2, 24]) {
    await size(w, h); await load()
    await js(`const m = window.__mock; m.write('notes/sun.md', '---\\ntitle: Xray sun\\n---\\n# Sun\\n')
      for (let i = 1; i <= ${n}; i++) { m.write('notes/moon' + i + '.md', '---\\ntitle: A rather long neighbour ' + i + '\\n---\\n'); m.link('notes/sun.md', 'notes/moon' + i + '.md') }`)
    await sleep(400)
    await key('k', 2); await type('Xray sun'); await sleep(300); await key('Enter'); await sleep(400)
    await key('g', 2)
    await until(`document.querySelector('.rings circle')`); await sleep(500)
    const fit = await js(`const area = document.querySelector('.graph').getBoundingClientRect(), bar = document.querySelector('.graph .bar').getBoundingClientRect(), head = document.querySelector('.graph h2').getBoundingClientRect()
      const rings = [...document.querySelectorAll('.rings circle')].map(c => c.getBoundingClientRect())
      return { n: rings.length, ok: rings.every(r => r.top >= head.bottom - 4 && r.bottom <= bar.top && r.left >= area.left && r.right <= area.right && r.width > 80) }`)
    check(`${w}x${h}, ${n} neighbours: rings fit above the control bar`, fit.n > 0 && fit.ok, JSON.stringify(fit))
    await shot(`orbit-${w}-${n}`)
  }
}

const started = Date.now()
try {
  const parts = { scrolling, views, safety, creating, screens, links, orbit }
  // Each scripts/ui-parts/<name>.mjs adds a part: `export default async (tools) => {...}`.
  const dir = new URL('./ui-parts/', import.meta.url)
  for (const f of existsSync(dir) ? readdirSync(dir) : []) parts[f.replace(/\.mjs$/, '')] = (await import(new URL(f, dir))).default
  const run = Object.entries(parts).filter(([name]) => !process.env.ONLY || process.env.ONLY.split(',').includes(name))
  const next = async () => { for (let p; (p = run.shift());) await part(...p) }
  await Promise.all(Array.from({ length: Number(process.env.JOBS) || 7 }, next))
} finally {
  clearTimeout(watchdog)
  await cleanup()
}
console.log(`${fails ? `${fails} FAILED` : 'ALL PASS'} in ${Math.round((Date.now() - started) / 1000)} s; screenshots: ${out}-*.png`)
process.exit(fails ? 1 : 0)
