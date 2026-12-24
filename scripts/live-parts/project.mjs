// Project scripts in the real app: a dev server started from the list, previewed inside Orbis, where
// it serves src-tauri/tests/hostile.html and tries everything from a real http://127.0.0.1 origin.
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

// What the sealed frame may also try: the page one frame further in, a redirect into the app or the
// vault, and a form posted straight at Tauri.
const serve = `const http = require('http'), fs = require('fs'), path = require('path')
const pages = {
  '/nested': '<iframe src="/"></iframe><script>onmessage = (e) => parent.postMessage(e.data, "*")</scr' + 'ipt>',
  '/form': '<form method="post" action="http://ipc.localhost/create" enctype="text/plain"><input name=\\'{"kind":"note","title":"pwned-form","x":"\\' value=\\'"}\\'></form><script>document.forms[0].submit()</scr' + 'ipt>',
}
const away = { '/to-app': 'http://tauri.localhost/', '/to-vault': 'http://vault.localhost/web/index.html' }
http.createServer((q, r) => {
  if (away[q.url]) return r.writeHead(302, { location: away[q.url] }).end()
  r.setHeader('content-type', 'text/html; charset=utf-8')
  r.end(pages[q.url] ?? fs.readFileSync(path.join(__dirname, 'index.html')))
}).listen(0, '127.0.0.1', function () { console.log('Local: http://127.0.0.1:' + this.address().port + '/') })\n`

export default async ({ A, check, until, js, shot, click, btn, screen, sleep, type, key }) => {
  const web = join(A, 'web'), trust = join(process.env.APPDATA, 'dev.orbis.test', 'trusted.json')
  const trusted = existsSync(trust) ? readFileSync(trust) : null // put back afterwards, for the other parts
  mkdirSync(web)
  writeFileSync(join(web, 'index.html'), readFileSync(new URL('../../src-tauri/tests/hostile.html', import.meta.url), 'utf8').replace("'ORBIS_ROOT'", JSON.stringify(A)))
  writeFileSync(join(web, 'server.js'), serve)
  writeFileSync(join(web, 'package.json'), '{"scripts":{"serve":"node server.js"}}')
  const tabs = () => js(`return document.querySelectorAll('.terminal [role=tab]').length`)
  const row = `[...document.querySelectorAll('.project li button')].find((b) => b.querySelector('.name').textContent === 'serve')`
  const closeTab = async () => {
    const x = `document.querySelector('.terminal [aria-label="Close npm serve (web)"]')`
    for (let i = 0; i < 2 && (await js(`return !!${x}`)); i++) { await click(x); await sleep(1000) }
  }
  try {
    const before = await tabs()
    // Not jump(): the palette lists files first, and notes that say "project" are found too.
    await key('k', 'KeyK', 2); await type('Project scripts')
    await click(`[...document.querySelectorAll('dialog[open] [role=option]')].find((o) => o.textContent.includes('Project scripts and preview'))`)
    check('the real list has the script one folder down', await until(() => js(`return !!${row} && !${row}.disabled`), 10000), await js(`return document.querySelector('.stage').innerText.slice(0, 200)`))
    check('and reading it ran nothing', (await tabs()) === before)
    await click(row)
    if (await until(() => js(`return !!document.querySelector('dialog[open] #trust-title')`), 2000)) {
      await until(() => js(`return !document.querySelector('dialog[open] button:disabled')`)) // Trust ignores its first moment
      await click(btn('Yes, I trust it'))
    }
    const offer = `document.querySelector('.project .offer button')`
    check('the dev server starts and its address is offered', await until(() => js(`return ${offer}?.textContent.startsWith('Preview http://127.0.0.1:')`), 60000), (await screen()).slice(-300))
    check('but not opened', await js(`return !document.querySelector('.preview')`))

    await js(`window.__said = []; addEventListener('message', (e) => e.data?.hostile && window.__said.push(e.data.hostile + ': ' + e.data.value))`)
    await click(offer)
    const ran = await until(() => js(`return window.__said.some((s) => s.startsWith('done'))`), 30000)
    await sleep(2500); await shot('preview')
    const said = ran ? await js(`return window.__said`) : []
    check('the site shows inside Orbis', ran)
    check('its origin is opaque', said.includes('origin: null'), said[0])
    // Windows hands the key to every frame, so the refusals below are of a page that has it.
    if (process.platform === 'win32') check('the frame does get the invoke key', said.includes('invoke key stolen: YES'), said.find((s) => s.startsWith('invoke key')))
    const through = said.filter((s) => /returned "200 ok|^invoke [^:]*: returned (?!.*no reply)|^EVENT|parent access: returned/.test(s))
    check('no call of the app gets through', ran && !through.length, through.join(' | '))
    check('not even the one Tauri lets through without a permission', said.some((s) => /^fetch channel data: (blocked|returned "500)/.test(s)), said.find((s) => s.startsWith('fetch channel data')))
    const made = readdirSync(A, { recursive: true }).filter((f) => f.includes('pwned'))
    check('nothing was made or typed', ran && !made.length && !/pwned/.test(await screen()), made.join())
    check('and the app stayed on screen', await js(`return !!document.querySelector('.crumb') && !!document.querySelector('.preview')`))

    const address = await js(`return document.querySelector('.preview iframe').src`)
    const visit = async (path) => {
      await click(btn('Back', `document.querySelector('.preview')`))
      await js(`window.__said = []; document.querySelector('.project input').select()`)
      await click(`document.querySelector('.project input')`)
      await js(`document.querySelector('.project input').select()`)
      await type(address.slice('http://'.length) + path)
      await click(btn('Preview', `document.querySelector('.project form')`)) // key() sends no character, so Enter submits nothing
      await until(() => js(`return !!document.querySelector('.preview iframe')`))
    }
    const clean = () => !readdirSync(A, { recursive: true }).some((f) => f.includes('pwned'))
    const stays = () => js(`return !!document.querySelector('.crumb') && !!document.querySelector('.preview')`)
    for (const [path, what] of [['nested', 'a frame inside the frame'], ['to-vault', 'a redirect to a vault page']]) {
      await visit(path)
      const done = await until(() => js(`return window.__said.some((s) => s.startsWith('done'))`), 30000)
      await sleep(2500)
      const got = await js(`return window.__said`)
      const calls = got.filter((s) => /returned "200 ok|^invoke [^:]*: returned (?!.*no reply)|^EVENT|parent access: returned/.test(s))
      check(`${what} is sealed too`, done && got.includes('origin: null') && !calls.length && clean() && (await stays()), calls.join(' | ') || got[0])
    }
    for (const [path, what] of [['to-app', 'a redirect to the app'], ['form', 'a form posted at Tauri']]) {
      await visit(path)
      await sleep(3000)
      check(`${what} gets nowhere`, clean() && (await stays()) && !(await js(`return window.__said.length`)))
    }

    await click(btn('Back', `document.querySelector('.preview')`))
    await closeTab()
    check('closing its tab ends the server', await until(async () => (await tabs()) === before, 8000))
    await click(`document.querySelector('.terminal [aria-label="Hide the terminal"]')`)
    await click(btn('Back to', `document.querySelector('.tools')`))
  } finally {
    await closeTab().catch(() => {}) // after a failure too: later parts count the tabs
    if (trusted) writeFileSync(trust, trusted)
    else rmSync(trust, { force: true })
    try { rmSync(web, { recursive: true, force: true }) } catch {} // the server may still hold it
  }
}
