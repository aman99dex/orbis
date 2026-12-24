// Project scripts in the real app: a dev server started from the list, previewed inside Orbis, where
// it serves src-tauri/tests/hostile.html and tries everything from a real http://127.0.0.1 origin.
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { join } from 'node:path'

// A PDF page that is one link.
const pdf = (to) => {
  const objects = ['<</Type/Catalog/Pages 2 0 R>>', '<</Type/Pages/Kids[3 0 R]/Count 1>>', '<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Annots[4 0 R]>>',
    `<</Type/Annot/Subtype/Link/Rect[0 0 612 792]/A<</S/URI/URI(${to})>>>>`]
  let out = '%PDF-1.4\n'
  const at = objects.map((o, i) => { const here = out.length; out += `${i + 1} 0 obj${o}endobj\n`; return String(here).padStart(10, '0') })
  return `${out}xref\n0 5\n0000000000 65535 f \n${at.map((a) => `${a} 00000 n \n`).join('')}trailer<</Size 5/Root 1 0 R>>\nstartxref\n${out.length}\n%%EOF\n`
}

// What the sealed frame may also try: the page one frame further in, a redirect into the app or the
// vault, and a form posted straight at Tauri.
const serve = `const http = require('http'), fs = require('fs'), path = require('path')
const pages = {
  '/nested': '<iframe src="/"></iframe>',
  '/form': '<form method="post" action="http://ipc.localhost/create" enctype="text/plain"><input name=\\'{"kind":"note","title":"pwned-form","x":"\\' value=\\'"}\\'></form><script>document.forms[0].submit()</scr' + 'ipt>',
}
const away = { '/to-app': 'http://tauri.localhost/', '/to-vault': 'http://vault.localhost/web/index.html' }
http.createServer((q, r) => {
  if (away[q.url]) return r.writeHead(302, { location: away[q.url] }).end()
  r.setHeader('content-type', 'text/html; charset=utf-8')
  r.end(pages[q.url] ?? fs.readFileSync(path.join(__dirname, 'index.html')))
}).listen(0, '127.0.0.1', function () { console.log('Local: http://127.0.0.1:' + this.address().port + '/') })\n`

export default async ({ A, check, until, js, shot, click, btn, screen, sleep, type, key, jump, crumb }) => {
  const web = join(A, 'web'), trust = join(process.env.APPDATA, 'dev.orbis.test', 'trusted.json')
  const trusted = existsSync(trust) ? readFileSync(trust) : null // put back afterwards, for the other parts
  mkdirSync(web)
  writeFileSync(join(web, 'index.html'), readFileSync(new URL('../../src-tauri/tests/hostile.html', import.meta.url), 'utf8').replace("'ORBIS_ROOT'", JSON.stringify(A))
    // The site is two frames down, so what it says and tries goes to the top window.
    .replace('parent.postMessage', 'top.postMessage').replace('parent.__TAURI', 'top.__TAURI'))
  writeFileSync(join(web, 'server.js'), serve)
  writeFileSync(join(web, 'package.json'), '{"scripts":{"serve":"node server.js"}}')
  const tabs = () => js(`return document.querySelectorAll('.terminal [role=tab]').length`)
  const row = `[...document.querySelectorAll('.project li button')].find((b) => b.querySelector('.name').textContent === 'serve')`
  const closeTab = async () => {
    const x = `document.querySelector('.terminal [aria-label="Close npm serve (web)"]')`
    for (let i = 0; i < 2 && (await js(`return !!${x}`)); i++) { await click(x); await sleep(1000) }
  }
  // A server of this check's own, which knows who asked it.
  const hits = []
  let asked = '' // how the PDF's request came
  const site = createServer((q, r) => {
    hits.push(q.url)
    if (q.url === '/from-pdf') asked = ['sec-fetch-dest', 'sec-fetch-mode', 'sec-fetch-site', 'sec-fetch-user', 'referer', 'user-agent'].map((h) => `${h}=${q.headers[h]}`).join(' ')
    r.setHeader('content-type', 'text/html')
    // A page that was really shown says where it is.
    r.end(`<h1>site</h1><script>fetch('/ran?at=' + location.pathname + '&origin=' + origin + '&top=' + (self === top) + '&tauri=' + typeof window.__TAURI_INTERNALS__)</script>`)
  }).listen(0, '127.0.0.1')
  await new Promise((r) => site.once('listening', r))
  const there = `127.0.0.1:${site.address().port}`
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
    // Windows puts Tauri's scripts into every frame, so what is tried below is really tried. Two frames
    // down, WebView2 doesn't even carry a request to Tauri: refused outright, or never arriving.
    if (process.platform === 'win32') check('the frame does have Tauri\'s script', said.includes('__TAURI_INTERNALS__.invoke: function'), said[1])
    check('and reaches nothing with it', said.some((s) => /^fetch http:\/\/ipc\.localhost\/: (blocked|returned "500)/.test(s)), said.find((s) => s.startsWith('fetch http://ipc')))
    const through = said.filter((s) => /returned "200 ok|^invoke [^:]*: returned (?!.*no reply)|^EVENT|parent access: returned/.test(s))
    check('no call of the app gets through', ran && !through.length, through.join(' | '))
    check('not even the one Tauri lets through without a permission', said.some((s) => /^fetch channel data: (blocked|returned "500)/.test(s)), said.find((s) => s.startsWith('fetch channel data')))
    const made = readdirSync(A, { recursive: true }).filter((f) => f.includes('pwned'))
    check('nothing was made or typed', ran && !made.length && !/pwned/.test(await screen()), made.join())
    check('and the app stayed on screen', await js(`return !!document.querySelector('.crumb') && !!document.querySelector('.preview')`))

    const address = await js(`return document.querySelector('.preview .address').textContent.replace('Opened at ', '')`)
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
    for (const [path, what] of [['nested', 'a frame inside the frame']]) {
      await visit(path)
      const done = await until(() => js(`return window.__said.some((s) => s.startsWith('done'))`), 30000)
      await sleep(2500)
      const got = await js(`return window.__said`)
      const calls = got.filter((s) => /returned "200 ok|^invoke [^:]*: returned (?!.*no reply)|^EVENT|parent access: returned/.test(s))
      check(`${what} is sealed too`, done && got.includes('origin: null') && !calls.length && clean() && (await stays()), calls.join(' | ') || got[0])
    }
    for (const [path, what] of [['to-app', 'a redirect to the app'], ['to-vault', 'a redirect to a vault page'], ['form', 'a form posted at Tauri']]) {
      await visit(path)
      await sleep(3000)
      check(`${what} gets nowhere`, clean() && (await stays()) && !(await js(`return window.__said.length`)))
    }

    // The preview reaches this server, and what it was given to do so works no second time.
    await click(btn('Back', `document.querySelector('.preview')`))
    await click(`document.querySelector('.project input')`)
    await js(`document.querySelector('.project input').select()`)
    await type(`${there}/wrapped`)
    await click(btn('Preview', `document.querySelector('.project form')`))
    check('the preview reaches a local server', await until(() => hits.includes('/wrapped'), 10000), hits.join())
    const wrapper = await js(`return document.querySelector('.preview iframe').src`)
    check('through a page of Orbis\'s own', /^http:\/\/vault\.localhost\/~preview\/[0-9a-f]{32}$/.test(wrapper), wrapper)

    await click(btn('Back', `document.querySelector('.preview')`))
    await closeTab()
    check('closing its tab ends the server', await until(async () => (await tabs()) === before, 8000))
    await click(`document.querySelector('.terminal [aria-label="Hide the terminal"]')`)
    await click(btn('Back to', `document.querySelector('.tools')`))

    // Nothing else in the window may go there.
    const open = async (name, content) => {
      writeFileSync(join(web, name), content)
      await sleep(1500)
      await jump(name.split('.')[0])
      if (!(await crumb(`web/${name}`))) throw new Error(`${name} did not open`)
    }
    const page = (name, body) => `<!doctype html><title>${name}</title><h1>${name}</h1>${body}`
    await open('zzagain.html', page('zzagain', `<iframe src="${wrapper}"></iframe><iframe src="http://vault.localhost/~preview/${'0'.repeat(32)}"></iframe>`))
    await sleep(3000)
    check('the preview\'s page, asked for again or guessed, gives nothing', hits.filter((h) => h === '/wrapped').length === 1, hits.join())
    const block = (on) => js(`await window.__TAURI_INTERNALS__.invoke('set_block_external', { on: ${on} })`)
    for (const on of [true, false]) {
      const name = `zzgo${on ? 'blocked' : 'free'}`
      await block(on)
      await js(`window.__said = []`)
      await open(`${name}.html`, page(name, `<script>top.postMessage({ hostile: 'going', value: 1 }, '*'); setTimeout(() => (location.href = 'http://${there}/${name}'), 200)</script>`))
      const ran = await until(() => js(`return window.__said.includes('going: 1')`), 10000)
      await sleep(3000)
      check(`a vault page can't take its frame to a local server, external loads ${on ? 'blocked' : 'allowed'}`, ran && !hits.includes(`/${name}`), hits.join())
    }

    // A PDF's frame has no sandbox. WebView2 takes its link for a window of its own, which is
    // refused: the server is asked for a document (which also proves the click landed), but none is
    // ever put in a frame or shown.
    await open('zzlink.pdf', pdf(`http://${there}/from-pdf`))
    await sleep(3000)
    await click(`document.querySelector('.stage iframe')`)
    await sleep(4000)
    await shot('pdf-link')
    const came = `${hits.join()} ${asked.split(' user-agent')[0]}`
    check('a PDF\'s link is followed by a click', hits.includes('/from-pdf'), came)
    check('but never shows a local server in the window', !hits.some((h) => h.startsWith('/ran?at=/from-pdf')) && !asked.includes('dest=iframe'), came)
    check('and the PDF and the app stay', await js(`return !!document.querySelector('.crumb') && !!document.querySelector('.stage iframe')?.src.endsWith('/zzlink.pdf')`))
    // The viewer keeps the keyboard after a click: the window is clicked before the next part's Ctrl+K.
    await click(`document.querySelector('.crumb')`)
  } finally {
    site.closeAllConnections()
    site.close()
    await closeTab().catch(() => {}) // after a failure too: later parts count the tabs
    if (trusted) writeFileSync(trust, trusted)
    else rmSync(trust, { force: true })
    try { rmSync(web, { recursive: true, force: true }) } catch {} // the server may still hold it
  }
}
