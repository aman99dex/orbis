// Drives the real Windows app (WebView2 over DevTools) with real clicks, keys and wheel, next to a
// real MCP client, and checks the files on disk. Everything happens in temporary folders.
//
//   npx tauri build --debug --no-bundle --config '{"identifier":"dev.orbis.test"}'
//   node scripts/live-check.mjs path/to/orbis.exe [screenshot-prefix]
//
// The test identifier keeps the real app's settings out of it.
import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'

const [exe, out = join(tmpdir(), 'orbis-live')] = process.argv.slice(2)
const PORT = +(process.env.LIVE_PORT ?? 9300 + (process.pid % 600))
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
let fails = 0
const check = (name, ok, extra = '') => { if (!ok) fails++; console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${extra !== '' ? `  (${extra})` : ''}`) }
async function until(f, ms = 5000) {
  for (const end = Date.now() + ms; ;) {
    try { const v = await f(); if (v) return v } catch {}
    if (Date.now() > end) return false
    await sleep(80)
  }
}

// An Obsidian-like folder and a second, standard one.
const base = mkdtempSync(join(tmpdir(), 'orbis-live-'))
const A = join(base, 'My Vault'), B = join(base, 'Second')
for (const d of ['Daily', 'Projects/Deep', '.obsidian']) mkdirSync(join(A, d), { recursive: true })
mkdirSync(B)
const long = Array.from({ length: 200 }, (_, i) => `## Part ${i}\n\nSome text for part ${i}.\n`).join('\n')
const odd = 'नोट #1 100% (é) & más.md'
writeFileSync(join(A, 'Home.md'), '# Home\n\nSee [[Long]] and [page](Projects/page.html).\n\n- [ ] first task\n- [x] done\n')
writeFileSync(join(A, 'Daily/Long.md'), `# Long\n\n${long}\nTHE-END\n`)
writeFileSync(join(A, 'Daily', odd), '# Odd name\r\n\r\nWindows line ends.\r\n')
writeFileSync(join(A, 'Projects/style.css'), 'h1 { color: rgb(1, 2, 3) }')
writeFileSync(join(A, 'Projects/page.html'), `<!doctype html><link rel=stylesheet href=style.css><h1>Page</h1><div style="height:4000px">tall</div><p id=end>end</p>`)
writeFileSync(join(A, 'Projects/Deep/locked.md'), '# Locked\n\nbody\n')
for (let i = 0; i < 150; i++) writeFileSync(join(A, `Daily/day-${String(i).padStart(3, '0')}.md`), `# Day ${i}\n`)
const disk = (p, root = A) => readFileSync(join(root, p), 'utf8')

let app, ws, send, errors
async function start(args) {
  app = spawn(exe, args, { env: { ...process.env, ORBIS_ROOT: '', WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT} --remote-allow-origins=*` }, stdio: ['ignore', 'ignore', 'inherit'] })
  app.done = new Promise((r) => app.on('exit', (code) => { app.code = code; r(code) }))
  const page = await until(async () => (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((t) => t.type === 'page' && t.url.includes('tauri.localhost')), 60000) // a new machine's first start is slow
  if (!page) throw new Error('the window did not open')
  ws = new WebSocket(page.webSocketDebuggerUrl)
  await new Promise((r) => ws.addEventListener('open', r))
  const pending = new Map(); let id = 0; errors = []
  ws.addEventListener('message', (m) => {
    const d = JSON.parse(m.data)
    if (d.method === 'Runtime.exceptionThrown') errors.push(d.params.exceptionDetails.exception?.description ?? d.params.exceptionDetails.text)
    if (d.method === 'Runtime.executionContextCreated') contexts.push(d.params.context)
    pending.get(d.id)?.(d); pending.delete(d.id)
  })
  send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })) })
  await send('Runtime.enable'); await send('Page.enable')
  await until(() => js(`return document.querySelectorAll('[role=treeitem]').length > 0`), 10000)
}
const contexts = []
async function js(body) {
  const r = await send('Runtime.evaluate', { expression: `(async () => { ${body} })()`, awaitPromise: true, returnByValue: true })
  if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description)
  return r.result?.result?.value
}
const shot = async (n) => writeFileSync(`${out}-${n}.png`, Buffer.from((await send('Page.captureScreenshot')).result.data, 'base64'))
const mouse = (type, x, y, o = {}) => send('Input.dispatchMouseEvent', { type, x, y, ...o })
async function click(expr, o = {}) {
  const p = await until(() => js(`const e = ${expr}; if (!e) return; e.scrollIntoView({ block: 'nearest' }); const r = e.getBoundingClientRect(); return r.width && [r.x + r.width / 2, r.y + r.height / 2]`))
  if (!p) throw new Error(`nothing to click: ${expr}`)
  await mouse('mouseMoved', ...p)
  for (const t of ['mousePressed', 'mouseReleased']) await mouse(t, ...p, { button: 'left', clickCount: 1, ...o })
}
const btn = (t, where = 'document') => `[...${where}.querySelectorAll('button,[role=menuitem]')].find(b => b.textContent.trim().startsWith(${JSON.stringify(t)}))`
const type = (text) => send('Input.insertText', { text })
async function key(k, code, modifiers = 0, vk = k.toUpperCase().charCodeAt(0)) {
  for (const t of ['rawKeyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type: t, key: k, code, modifiers, windowsVirtualKeyCode: vk })
}
const wheel = async (sel, dy, n) => {
  const p = await js(`const r = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]`)
  for (let i = 0; i < n; i++) { await mouse('mouseWheel', ...p, { deltaX: 0, deltaY: dy }); await sleep(20) }
  await sleep(400)
}
async function jump(q) { // Ctrl+K, type, Enter
  const open = () => js(`return document.activeElement?.tagName === 'INPUT' && !!document.querySelector('dialog[open], [role=dialog]')`)
  if (await open()) throw new Error('the palette was already open')
  await key('k', 'KeyK', 2)
  if (!(await until(open))) throw new Error('Ctrl+K did not open the palette')
  await type(q); await sleep(500)
  await key('Enter', 'Enter', 0, 13)
}
const crumb = (p) => until(() => js(`return document.querySelector('.crumb')?.dataset.path === ${JSON.stringify(p)}`))
const text = () => js(`return document.querySelector('.stage').innerText`)

// A real agent: the same program as an MCP server.
async function agent(root) {
  const p = spawn(exe, ['mcp', '-root', root], { stdio: ['pipe', 'pipe', 'inherit'] })
  let buf = '', id = 0; const pending = new Map()
  p.stdout.on('data', (d) => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { const m = JSON.parse(buf.slice(0, i)); buf = buf.slice(i + 1); pending.get(m.id)?.(m) } })
  const rpc = (method, params) => new Promise((r) => { pending.set(++id, r); p.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n') })
  await rpc('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'claude-code', version: '1' } })
  p.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
  return { stop: () => p.stdin.end(), call: async (name, args) => { const r = await rpc('tools/call', { name, arguments: args }); if (r.error || r.result.isError) throw new Error(JSON.stringify(r)); return r.result.content[0].text } }
}

const dog = setTimeout(() => { console.log('FAIL  timed out'); app?.kill(); process.exit(1) }, 300_000)
let mcp
const part = async (name, f) => { try { await f() } catch (e) { check(name, false, e.message); await shot('failed').catch(() => {}) } }
try {
  await start(['-root', B]); await key('w', 'KeyW', 2) // first run in an empty folder
  check('an empty folder gets the standard layout', existsSync(join(B, 'notes')))
  const at = await js(`return [screenX, screenY, screenX + innerWidth, screenY + innerHeight, screen.availLeft, screen.availTop, screen.availLeft + screen.availWidth, screen.availTop + screen.availHeight, devicePixelRatio]`)
  check('the window opens inside the screen, whatever its scaling', at[0] >= at[4] - 1 && at[1] >= at[5] - 1 && at[2] <= at[6] + 1 && at[3] <= at[7] + 1, at.join())
  await shot('empty'); await click(`document.querySelector('[aria-label="Close window"]')`); await Promise.race([app.done, sleep(5000)])
  check('the close button ends the app', app.code === 0, app.code)

  await start(['-root', A])
  check('an existing folder is not rearranged', readdirSync(A).sort().join() === '.obsidian,.orbis,Daily,Home.md,Projects', readdirSync(A).join())
  await until(() => js(`return document.querySelector('[role=tree]').innerText.includes('Home')`), 10000)
  await shot('vault')

  await part('create a note', async () => {
    await click(btn('New')); await click(btn('Note', `document.querySelector('[role=menu]')`))
    await until(() => js(`return !!document.querySelector('.cm-content')`)); await sleep(300)
    await shot('new-note')
    await type('My first plan'); await key('End', 'End', 2, 35); await key('Enter', 'Enter', 0, 13); await type('Hello from a real keyboard ✓ नमस्ते')
    const made = await until(() => readdirSync(A, { recursive: true }).find((f) => f.endsWith('.md') && !f.startsWith('.') && disk(f).includes('real keyboard ✓ नमस्ते')))
    check('a new note is on disk with what was typed', !!made && disk(made).startsWith('# My first plan\n'), made)
    check('its title follows the heading', await until(() => js(`return document.querySelector('[role=tree]').innerText.includes('My first plan')`)))
    await key('e', 'KeyE', 2); await jump('Home')
    check('leaving it names the file after its title', await until(() => existsSync(join(A, 'My first plan.md')) && !existsSync(join(A, made))))
  })

  await part('read', async () => {
    check('Ctrl+K opens a file', await crumb('Home.md'))
    await click(`document.querySelector('.stage input[type=checkbox]')`)
    check('ticking a task writes that line', await until(() => disk('Home.md').includes('- [x] first task')))
    await click(`[...document.querySelectorAll('.stage a')].find(a => a.textContent === 'Long')`)
    check('a [[link]] opens', await crumb('Daily/Long.md'))
    await until(() => js(`return document.querySelector('.stage').innerText.includes('THE-END')`))
    await wheel('.stage', 4000, 25)
    check('the wheel reaches the end of a long note', await js(`const s = window.getSelection(); const w = document.createTreeWalker(document.querySelector('.stage'), 4); let n; while ((n = w.nextNode())) if (n.data.includes('THE-END')) { const r = document.createRange(); r.selectNode(n); const b = r.getBoundingClientRect(); return b.top > 0 && b.bottom < innerHeight }`))
    await wheel('[role=tree]', 3000, 10)
    check('the wheel reaches the end of the file tree', await js(`const e = [document.querySelector('[role=tree]'), ...document.querySelectorAll('[role=tree] *'), document.querySelector('[role=tree]').parentElement].find(e => e.scrollHeight > e.clientHeight + 4 && getComputedStyle(e).overflowY !== 'visible'); return e && e.scrollTop + e.clientHeight >= e.scrollHeight - 2`))
    await jump('Odd name'); check('a file with an awkward name opens', await crumb(`Daily/${odd}`))
  })

  await part('html', async () => {
    await jump('page'); await crumb('Projects/page.html'); await sleep(800)
    const ctx = () => contexts.filter((c) => c.origin === '://' || c.origin.includes('vault') || c.origin === 'null').pop()
    await shot('html')
    const targets = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()
    const frame = targets.find((t) => t.type === 'iframe' && t.url.includes('vault'))
    let r, f
    const code = `JSON.stringify([getComputedStyle(document.querySelector('h1')).color, scrollY + innerHeight >= document.documentElement.scrollHeight - 2])`
    if (frame) { f = new WebSocket(frame.webSocketDebuggerUrl); await new Promise((r) => f.addEventListener('open', r)) }
    await until(async () => {
      await wheel('.stage iframe', 3000, 5)
      r = f ? await new Promise((r) => { f.addEventListener('message', (m) => r(JSON.parse(m.data)), { once: true }); f.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression: code } })) })
        : await send('Runtime.evaluate', { expression: code, contextId: ctx()?.id })
      return r?.result?.result?.value?.endsWith('true]')
    }, 12000)
    f?.close()
    check('an HTML page loads its stylesheet and scrolls to its end', r?.result?.result?.value === '["rgb(1, 2, 3)",true]', JSON.stringify(r?.result?.result?.value ?? r))
  })

  mcp = await agent(A)
  await part('agent', async () => {
    await jump('Home'); await crumb('Home.md')
    const before = disk('Home.md')
    await mcp.call('orbis_append', { path: 'Home.md', content: '\nWritten by the agent.\n' })
    check('an agent edit appears in the open note with its name', await until(async () => /Claude Code (added|changed)/.test(await text()) && (await text()).includes('Written by the agent')))
    await shot('agent')
    await click(btn('Undo', `document.querySelector('.stage')`))
    check('Undo puts the note back exactly', await until(() => disk('Home.md') === before), JSON.stringify(disk('Home.md').slice(-60)))
    await key('e', 'KeyE', 2); await until(() => js(`return !!document.querySelector('.cm-content')`))
    await click(`document.querySelector('.cm-content .cm-line:last-child')`); await key('End', 'End', 2, 35)
    await type('MINE '); await mcp.call('orbis_append', { path: 'Home.md', content: 'THEIRS\n' })
    await until(() => js(`return !!document.querySelector('.conflict')`), 4000)
    await sleep(900)
    const shown = await js(`return !!document.querySelector('.conflict')`)
    check('typing during an agent edit loses neither side', shown ? disk('Home.md').includes('THEIRS') : /MINE/.test(disk('Home.md')) && /THEIRS/.test(disk('Home.md')), shown ? 'asks which to keep' : 'merged')
    if (shown) {
      await shot('conflict'); await click(btn('Keep mine')); await until(() => disk('Home.md').includes('MINE'))
      const hist = join(A, '.orbis/history/Home.md.versions')
      check('Keep mine keeps the agent version in history', disk('Home.md').includes('MINE') && readdirSync(hist).some((f) => readFileSync(join(hist, f), 'utf8').includes('THEIRS')))
    }
    const made = await mcp.call('orbis_write', { type: 'note', title: 'Agent idea', content: '# Agent idea\n\nhi\n', summary: 'An idea' })
    check('a note made by an agent shows up by itself', await until(() => js(`return document.querySelector('[role=tree]').innerText.includes('Agent idea')`)), made.slice(0, 80))
  })

  await part('many writers', async () => {
    writeFileSync(join(A, 'shared.md'), '# Shared\n')
    const two = await agent(A)
    await Promise.all([mcp, two].flatMap((a, n) => Array.from({ length: 30 }, (_, i) => a.call('orbis_append', { path: 'shared.md', content: `line-${n}-${i}` }))))
    two.stop()
    const lines = new Set(disk('shared.md').match(/line-\d-\d+/g))
    check('two agents writing one note at once lose nothing', lines.size === 60, `${lines.size} of 60`)
  })

  await part('drawing', async () => {
    await mcp.call('orbis_write', { path: 'flow.excalidraw', content: JSON.stringify({ type: 'excalidraw', elements: [
      { type: 'rectangle', id: 'a', x: 0, y: 0, width: 160, height: 60, label: { text: 'Start' } }, { type: 'ellipse', id: 'b', x: 260, y: 0, width: 160, height: 60 },
      { type: 'arrow', x: 160, y: 30, width: 100, height: 0, start: { id: 'a' }, end: { id: 'b' } }] }), title: 'Flow chart', summary: 'A drawing' })
    await until(() => js(`return document.querySelector('[role=tree]').innerText.includes('Flow chart')`))
    await jump('Flow chart')
    check('a drawing written by an agent opens on the canvas', (await crumb('flow.excalidraw')) && await until(() => js(`return !!document.querySelector('.excalidraw canvas.interactive')`), 20000)); await sleep(800)
    const box = await js(`const r = document.querySelector('.excalidraw canvas.interactive').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height * 0.75]`)
    await mouse('mouseMoved', ...box); await key('r', 'KeyR'); await sleep(200)
    await mouse('mousePressed', ...box, { button: 'left', clickCount: 1 })
    for (let i = 1; i <= 5; i++) await mouse('mouseMoved', box[0] + i * 20, box[1] + i * 10, { button: 'left', buttons: 1 })
    await mouse('mouseReleased', box[0] + 100, box[1] + 50, { button: 'left', clickCount: 1 })
    check('drawing a shape saves the file', await until(() => JSON.parse(disk('flow.excalidraw')).elements.filter((e) => !e.isDeleted).length === 5, 8000), JSON.parse(disk('flow.excalidraw')).elements.map((e) => e.type).join())
    await shot('drawing')
  })

  await part('find, tags and tasks', async () => {
    writeFileSync(join(A, 'Zoo.md'), '---\ntags: animals\n---\n# Zoo\n\nThe zebra sleeps.\n\n- [ ] feed the zebra due: 2020-01-02\n')
    await until(() => js(`return document.querySelector('[role=tree]').innerText.includes('Zoo')`))
    await key('f', 'KeyF', 10); await until(() => js(`return document.activeElement?.getAttribute('aria-label') === 'Find'`))
    await type('zebra'); await until(() => js(`return document.querySelectorAll('.pane.find mark').length === 2`))
    await click(btn('Replace', `document.querySelector('.stage')`)); await click(`document.querySelector('[aria-label="Replace with"]')`); await type('okapi')
    await until(() => js(`return [...document.querySelectorAll('.pane.find ins')].filter(e => e.textContent === 'okapi').length === 2 && !document.querySelector('.pane.find .apply').disabled`)); await click(`document.querySelector('.pane.find .apply')`)
    check('replace changes the notes', await until(() => !disk('Zoo.md').includes('zebra') && disk('Zoo.md').includes('feed the okapi')), disk('Zoo.md'))
    await shot('replace'); await click(btn('Undo this replace'))
    check('and can be undone', await until(() => disk('Zoo.md').includes('feed the zebra')))
    await click(btn('Tags', `document.querySelector('.panes')`))
    await click(`[...document.querySelectorAll('.tags .all button')].find(b => b.textContent.startsWith('#animals'))`)
    await js(`const i = document.querySelector('[aria-label="New name for the tag"]'); i.focus(); i.select()`); await type('beasts'); await click(btn('Rename everywhere'))
    check('renaming a tag edits the note', await until(() => disk('Zoo.md').includes('beasts')), disk('Zoo.md').slice(0, 60))
    await click(btn('Tasks', `document.querySelector('.panes')`))
    await click(`[...document.querySelectorAll('.pane.tasks li')].find(l => l.textContent.includes('feed the zebra')).querySelector('input[type=checkbox]')`)
    check('ticking in the task list edits the note', await until(() => disk('Zoo.md').includes('- [x] feed the zebra')))
  })

  await part('pdf', async () => {
    const body = ['<< /Type /Catalog /Pages 2 0 R >>', '<< /Type /Pages /Kids [3 0 R] /Count 1 >>', '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>',
      '<< /Length 48 >>\nstream\nBT /F1 18 Tf 20 100 Td (Xylophone invoice) Tj ET\nendstream', '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>']
    let pdf = '%PDF-1.4\n'; const at = body.map((o, i) => { const p = pdf.length; pdf += `${i + 1} 0 obj\n${o}\nendobj\n`; return p })
    const x = pdf.length; pdf += `xref\n0 6\n0000000000 65535 f \n${at.map((p) => String(p).padStart(10, '0') + ' 00000 n \n').join('')}trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n${x}\n%%EOF\n`
    writeFileSync(join(A, 'scan.pdf'), pdf); writeFileSync(join(A, 'broken.pdf'), '%PDF-1.4\nnot really')
    check('text inside a PDF is found', await until(async () => (await mcp.call('orbis_search', { query: 'xylophone' })).includes('scan.pdf'), 20000))
  })

  await part('locked', async () => {
    chmodSync(join(A, 'Projects/Deep/locked.md'), 0o444)
    await jump('Locked'); if (!(await crumb('Projects/Deep/locked.md'))) throw new Error('Locked did not open')
    if (!(await js(`return !!document.querySelector('.cm-content')`))) await key('e', 'KeyE', 2)
    await until(() => js(`return !!document.querySelector('.cm-content')`))
    await click(`document.querySelector('.cm-content .cm-line:last-child')`); await type('TRY'); await sleep(1500)
    const said = await js(`return document.querySelector('.error')?.innerText`)
    check('a read-only file says so or saves, never silently fails', !!said || disk('Projects/Deep/locked.md').includes('TRY'), said ?? await js(`return document.activeElement.className + ' | ' + document.querySelector('.stage').innerText.slice(0, 200)`)); await shot('locked')
    chmodSync(join(A, 'Projects/Deep/locked.md'), 0o666); await type('!'); await sleep(1200)
    check('and saves once it can', disk('Projects/Deep/locked.md').includes('TRY!'))
  })

  // Real shells. One stays open for the hostile page below to aim at.
  const screen = () => js(`return [...document.querySelectorAll('.terminal .screen:not(.off) .xterm-rows > div')].map((r) => r.textContent.replace(/\\u00a0/g, ' ').trimEnd()).join('\\n')`)
  const says = (t, ms = 15000) => until(async () => (await screen()).includes(t), ms)
  const line = async (t) => {
    for (const c of t) for (const [type, text] of [['keyDown', c], ['keyUp']]) await send('Input.dispatchKeyEvent', { type, key: c, text })
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r' }); await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 })
  }
  const pings = () => (execFileSync('tasklist', ['/fi', 'imagename eq PING.EXE', '/nh']).toString().match(/PING\.EXE/gi) ?? []).length
  await part('terminal', async () => {
    await key('`', 'Backquote', 2, 192)
    check('Ctrl+` opens a real shell in the folder', await says('My Vault', 60000), (await screen()).slice(-200))
    await line('"ready" | Set-Content made-by-shell.md; echo ("4" + "2x")')
    check('typing into it runs commands there', await says('42x') && existsSync(join(A, 'made-by-shell.md')))
    const before = pings()
    await line('ping -t 127.0.0.1'); await says('127.0.0.1: bytes')
    await click(`document.querySelector('.terminal [aria-label="Hide the terminal"]')`)
    await jump('Home'); await crumb('Home.md'); await sleep(1500)
    check('a file it makes shows up in the list', await until(() => js(`return document.querySelector('[role=tree]').innerText.includes('made-by-shell')`)))
    check('a program goes on while hidden and other notes are read', pings() === before + 1)
    await key('`', 'Backquote', 2, 192); await shot('terminal')
    await click(`document.querySelector('.terminal .tab.on .x')`)
    check('closing its tab asks first', await until(() => js(`return document.querySelector('.terminal [role=alert]')?.textContent.includes('ping is still running')`)), await js(`return document.querySelector('.terminal')?.innerText.slice(0, 200)`))
    await click(`document.querySelector('.terminal .tab.on .x')`)
    check('and then ends it', await until(() => pings() === before, 8000), `${before} before, ${pings()} now`)

    await key('`', 'Backquote', 2, 192); await says('My Vault', 30000)
    await line('ping -t 127.0.0.1'); await says('127.0.0.1: bytes'); await key('c', 'KeyC', 2)
    check('Ctrl+C stops a program', await until(() => pings() === before))
    await line('1..30000; echo ("do" + "ne")'); const t = Date.now()
    await sleep(300); check('the app answers during a flood', await js(`return new Promise((r) => { const t = performance.now(); setTimeout(() => r(performance.now() - t < 1500), 0) })`))
    check('and the flood is drawn to its end', await says('done', 40000), `${Date.now() - t} ms`)
    await line('echo "नमस्ते é ✓"'); check('other scripts are shown', await says('नमस्ते é ✓'), (await screen()).slice(-200))
    await key('`', 'Backquote', 2, 192) // hides it, and gives the keyboard back
  })

  // Each scripts/live-parts/<name>.mjs adds a part: `export default async (tools) => {...}`.
  const dir = new URL('./live-parts/', import.meta.url)
  for (const f of existsSync(dir) ? readdirSync(dir) : []) {
    const { default: checks } = await import(new URL(f, dir))
    await part(f.replace(/\.mjs$/, ''), () => checks({ A, B, exe, sleep, check, until, js, shot, mouse, click, btn, type, key, wheel, jump, crumb, text, disk, screen, says, line, agent }))
  }

  // The page tries every way it knows to call the app; docs in the file itself.
  await part('hostile page', async () => {
    writeFileSync(join(A, 'Projects/hostile.html'), readFileSync(new URL('../src-tauri/tests/hostile.html', import.meta.url), 'utf8').replace("'ORBIS_ROOT'", JSON.stringify(A)))
    const yes = join(process.env.APPDATA, 'dev.orbis.test', 'trusted.json') // the test app's own; earlier parts may have said yes
    const always = join(process.env.APPDATA, 'dev.orbis.test', 'agent-always.json')
    rmSync(yes, { force: true }); rmSync(always, { force: true })
    await js(`window.__said = []; onmessage = (e) => e.data?.hostile && window.__said.push(e.data.hostile + ': ' + e.data.value)`)
    await sleep(1500); await jump('Hostile page'); if (!(await crumb('Projects/hostile.html'))) throw new Error('it did not open')
    const ran = await until(() => js(`return window.__said.some((s) => s.startsWith('done'))`), 30000)
    await sleep(2500); await shot('hostile')
    const made = readdirSync(A, { recursive: true }).filter((f) => f.includes('pwned'))
    check('nor say yes to running programs', ran && !existsSync(yes))
    check('nor let Claude write without asking', ran && !existsSync(always))
    check('nor type into an open terminal', ran && !/pwned/.test(await screen()) && (await js(`return document.querySelectorAll('.terminal [role=tab]').length`)) === 1)
    check('a hostile page cannot reach the app', ran && !made.length && (await js(`return !!document.querySelector('.crumb')`)), made.join() || (await js(`return window.__said.filter((s) => /EVENT|parent access|another vault/.test(s)).join(' | ')`)))
  })

  // Maths, diagrams, pasted pictures, boards and renames through the real commands and security policy.
  await part('rich notes', async () => {
    writeFileSync(join(A, 'Rich.md'), '# Rich\n\nInline $a^2+b^2$ and ==marked==.\n\n```mermaid\ngraph TD; Start-->Finish\n```\n\nSee [[Plan B]].\n')
    writeFileSync(join(A, 'Plan B.md'), '---\nstatus: todo\n---\n# Plan B\n\nText.\n')
    await until(() => js(`return document.querySelector('[role=tree]').innerText.includes('Rich')`))
    await jump('Rich'); await crumb('Rich.md')
    check('maths and diagrams are drawn', await until(() => js(`return !!document.querySelector('.stage .katex') && !!document.querySelector('.stage svg[id]')`), 15000))
    await shot('rich')
    await key('e', 'KeyE', 2); await until(() => js(`return !!document.querySelector('.cm-content')`))
    await click(`document.querySelector('.cm-content .cm-line:last-child')`); await key('End', 'End', 2, 35)
    await js(`const c = document.createElement('canvas'); c.width = c.height = 4; const b = await new Promise((r) => c.toBlob(r)); const d = new DataTransfer(); d.items.add(new File([b], 'shot.png', { type: 'image/png' })); document.querySelector('.cm-content').dispatchEvent(new ClipboardEvent('paste', { clipboardData: d, bubbles: true, cancelable: true }))`)
    const png = await until(() => readdirSync(A, { recursive: true }).find((f) => f.endsWith('.png') && !f.startsWith('.')))
    check('a pasted picture is saved and linked', !!png && await until(() => /!\[[^\]]*\]\([^)]+\.png\)|!\[\[[^\]]+\.png/.test(disk('Rich.md'))), png)
    await key('e', 'KeyE', 2)
    check('and shows in the note', await until(() => js(`return [...document.querySelectorAll('.stage img')].some((i) => i.naturalWidth === 4)`)))
  })

  await part('board', async () => {
    writeFileSync(join(A, 'Work.view.json'), '{"view":"board","group":"status"}')
    await until(() => js(`return document.querySelector('[role=tree]').innerText.includes('Work')`))
    await jump('Work')
    check('a board opens and shows notes by property', (await crumb('Work.view.json')) && await until(() => js(`return document.querySelector('[data-lane=todo]')?.innerText.includes('Plan B')`)), await js(`return document.querySelector('.stage')?.innerText.slice(0, 200)`))
    await shot('board')
  })

  await part('rename', async () => {
    await mcp.call('orbis_move', { path: 'Plan B.md', new_path: 'Projects/Plan C.md' })
    check('moving a note fixes the links to it', existsSync(join(A, 'Projects/Plan C.md')) && await until(() => disk('Rich.md').includes('[[Plan C]]')), disk('Rich.md').slice(-120))
    const moved = JSON.parse(await js(`return JSON.stringify(await window.__TAURI_INTERNALS__.invoke('rename_folder', { path: 'Projects', to: 'Old projects' }))`))
    check('renaming a folder takes its files and links along', moved.path === 'Old projects' && existsSync(join(A, 'Old projects/Plan C.md')) && !existsSync(join(A, 'Projects')) && disk('Home.md').includes('(Old%20projects/page.html)'), disk('Home.md').slice(0, 120))
    await sleep(1500); await jump('Plan B')
    check('and its files open from there', await crumb('Old projects/Plan C.md'), await js(`return document.querySelector('.crumb')?.dataset.path + ' ' + document.querySelector('dialog[open], [role=dialog]')?.innerText`))
  })

  await part('close', async () => {
    await jump('Day 3'); await sleep(500)
    if (!(await js(`return !!document.querySelector('.cm-content')`))) await key('e', 'KeyE', 2)
    await until(() => js(`return !!document.querySelector('.cm-content')`))
    const path = await js(`return document.querySelector('.crumb').dataset.path`)
    await click(`document.querySelector('.cm-content .cm-line:last-child')`); await type('LAST SECOND')
    const shut = () => click(`document.querySelector('[aria-label="Close window"]')`), before = pings()
    if (await js(`return !document.querySelector('.terminal')?.offsetHeight`)) await key('`', 'Backquote', 2, 192)
    await click(`document.querySelector('.terminal .screen:not(.off)')`); await line('ping -t 127.0.0.1'); await until(() => pings() > before)
    await shut()
    check('a program in the terminal is worth a warning before closing', await until(() => js(`return document.querySelector('.error')?.innerText.includes('ping is still running')`)) && app.code === undefined)
    await shut(); await Promise.race([app.done, sleep(6000)])
    check('and ends with the app', await until(() => pings() === before))
    check('closing right after typing still saves', app.code === 0 && disk(path).includes('LAST SECOND'), `${path}, exit ${app.code}`)
    check('no errors in the page', errors.length === 0, errors[0] ?? '')
    await start([])
    check('it reopens the last folder and document', await crumb(path) && (await js(`return document.body.innerText.includes('My Vault')`)))
    await click(`[...document.querySelectorAll('button')].find(b => b.textContent.includes('My Vault'))`)
    await click(btn('Second')); await sleep(2500)
    check('switching to a recent folder works', await until(() => js(`return document.body.innerText.includes('Second') && !document.querySelector('[role=tree]').innerText.includes('Daily')`)))
    await shot('switched')
    await click(btn('New')); await click(btn('Note', `document.querySelector('[role=menu]')`))
    await until(() => js(`return !!document.querySelector('.cm-content')`)); await sleep(300); await type('SECOND-FOLDER')
    check('new notes go into the folder now open', await until(() => readdirSync(join(B, 'notes')).some((f) => disk(`notes/${f}`, B).includes('SECOND-FOLDER'))))
  })
} catch (e) { check('the run finished', false, e.stack) }
clearTimeout(dog); mcp?.stop(); app?.kill(); ws?.close()
await sleep(500)
try { rmSync(base, { recursive: true, force: true }) } catch {}
console.log(fails ? `${fails} FAILED` : 'ALL PASS')
process.exit(fails ? 1 : 0)
