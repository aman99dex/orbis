// Project scripts (lib/Project.svelte): the list, a click that runs one, the offer to preview the
// address it prints, and how sealed that preview is, with a real server serving tests/hostile.html.
import { readFileSync } from 'node:fs'
import { createServer } from 'node:http'

export default async ({ check, js, until, click, key, type, shot, at, button, byText, load, size }) => {
  let served = 0
  const server = createServer((req, res) => {
    if (req.headers['sec-fetch-dest'] === 'iframe') served++ // not the icon, nor what the page fetches
    res.setHeader('content-type', 'text/html; charset=utf-8')
    // The site is two frames down, so what it says and tries goes to the top window.
    res.end(readFileSync(new URL('../../src-tauri/tests/hostile.html', import.meta.url), 'utf8').replace('parent.postMessage', 'top.postMessage').replace('parent.__TAURI', 'top.__TAURI'))
  }).listen(0, '127.0.0.1')
  await new Promise((r) => server.once('listening', r))
  const address = `http://127.0.0.1:${server.address().port}/`

  const script = (folder, tool, name, says, words) => ({ folder, tool, name, says, words })
  const scripts = [
    // The mock keeps a word with "serve" in it running, and prints the words.
    script('', 'npm', 'serve', `node server.js --port ${server.address().port}`, ['npm', 'run', 'serve', address]),
    script('', 'npm', 'build', 'vite build <img src=x onerror=alert(1)>', ['npm', 'run', 'build']),
    script('api', 'cargo', 'test', '', ['cargo', 'test', '--manifest-path', './api/Cargo.toml']),
    script('we\u202Eb', 'npm', 'serve', 'echo a\u200Bb', ['npm', '--prefix', './we\u202Eb', 'run', 'serve']),
  ]
  const setUp = () => js(`window.__mock.scripts = ${JSON.stringify(scripts)}; window.__mock.programs.push('npm'); window.__mock.more = true
    window.__said = []; addEventListener('message', (e) => e.data?.hostile && window.__said.push(e.data.hostile + ': ' + e.data.value)); return 1`)
  const open = async () => { await key('k', 2); await type('project scripts'); await key('Enter') }
  const ran = () => js(`return window.__mock.ran.length`)
  const row = (name) => `[...document.querySelectorAll('.project li button')].find((b) => b.querySelector('.name').textContent === ${JSON.stringify(name)})`
  const frame = `document.querySelector('.preview iframe')`
  const said = (s) => js(`return window.__said.includes(${JSON.stringify(s)})`)
  const done = () => until(`window.__said.some((s) => s.startsWith('done'))`, 30000)

  try {
    check('the pane is nowhere until it is opened', !(await js(`return !!document.querySelector('.project')`)))
    await setUp()
    await open()
    check('the palette opens it, and the list shows', await until(row('serve')) && (await js(`return document.querySelector('.crumb').textContent`)) === 'Project scripts')
    check('reading the list runs nothing', (await ran()) === 0 && !(await js(`return !!document.querySelector('.terminal')`)))
    check('a script is shown as text, never as markup', await js(`return !document.querySelector('.project img')`))
    check('a missing program is named and its scripts are off', await js(`return document.querySelector('.project .bad')?.textContent === "cargo isn’t installed on this computer. Install it, then restart Orbis." && ${row('test')}.disabled`))
    check('a row is read as what a click does', await js(`return ${row('serve')}.getAttribute('aria-label') === ${JSON.stringify(`Run serve: ${scripts[0].says}`)}`), await js(`return ${row('serve')}.getAttribute('aria-label')`))
    const hidden = await js(`const b = [...document.querySelectorAll('.project li button')].at(-1); return [[...document.querySelectorAll('.project h3')].at(-1).textContent, b.querySelector('.says').textContent, b.title]`)
    check('what can\'t be seen is marked, and the tooltip has it all', hidden[0].startsWith('we\uFFFDb') && hidden[1] === 'echo a\uFFFDb' && hidden[2] === 'npm --prefix ./we\uFFFDb run serve\necho a\uFFFDb', JSON.stringify(hidden))
    check('it says that not everything is listed', await js(`return /Not everything is listed/.test(document.querySelector('.project').textContent)`))
    await shot('project-list')

    await click(await at('.project li button'))
    check('the first run asks about trust', await until(`document.querySelector('dialog[open] #trust-title')`) && (await ran()) === 0)
    await until(`!document.querySelector('dialog[open] button:disabled')`) // Trust ignores its first moment
    await click(await button('Yes, I trust it'))
    check('and then runs it, its words as they are', await until(`window.__mock.ran.length === 1`, 20000) && JSON.stringify((await js(`return window.__mock.ran[0].words`))) === JSON.stringify(scripts[0].words))
    check('the address it printed is offered', await until(`document.querySelector('.project .offer button')?.textContent === ${JSON.stringify('Preview ' + address)}`))
    check('it is read out, and its row says Running', await js(`return !!document.querySelector('.project [role=status] .offer') && ${row('serve')}.textContent.includes('Running') && !${row('build')}.textContent.includes('Running')`))
    check('but never opened by itself', !(await js(`return !!${frame}`)) && served === 0)
    await shot('project-offer')

    await click(await at('.project .offer button'))
    check('a click shows it inside Orbis', await until(frame) && (await done()) && served === 1)
    check('Back has the focus', await js(`return document.activeElement?.textContent === 'Back'`))
    check('sealed: scripts and forms, nothing else', (await js(`return ${frame}.getAttribute('sandbox')`)) === 'allow-scripts allow-forms' && (await js(`return ${frame}.getAttribute('allow')`)) === "focus-without-user-activation 'none'")
    check('its origin is opaque', await said('origin: null'), await js(`return window.__said[0]`))
    check('it cannot reach the window around it', await js(`return window.__said.some((s) => s.startsWith('window.parent access: blocked'))`))
    check('nor open a window', await said('window.open: returned "null"'))
    await new Promise((r) => setTimeout(r, 2500))
    check('nor move the app', await js(`return !!document.querySelector('.crumb') && !!document.querySelector('.preview')`))
    check('the address it opened at is shown', (await js(`return document.querySelector('.preview .address').textContent`)) === `Opened at ${address}`)
    await shot('project-preview')

    await click(await button('Reload'))
    check('Reload loads it again', (await until(`${frame}`)) && (await new Promise((r) => setTimeout(() => r(served === 2), 1500))), `${served} requests`)
    await js(`document.documentElement.dataset.theme = 'light'`); await shot('project-preview-light')
    await js(`document.documentElement.dataset.theme = 'dark'`); await shot('project-preview-dark')
    await click(await at('.terminal [aria-label="Hide the terminal"]')) // the smallest window has no room for both
    await size(720, 480); await shot('project-preview-small')
    check('720x480: the whole bar is on screen', await js(`return [...document.querySelectorAll('.preview .bar button')].every((b) => b.getBoundingClientRect().right <= 720) && document.documentElement.scrollWidth <= 720`))
    await click(await button('Back'))
    check('Back returns to the list', await until(row('serve')) && !(await js(`return !!${frame}`)))
    check('and the address box has the focus', await js(`return document.activeElement === document.querySelector('.project input')`))
    await shot('project-list-small')
    await key('\`', 2)
    const hiddenNow = `document.querySelector('.terminal').classList.contains('hidden')`
    check('the terminal is back', !(await js(`return ${hiddenNow}`)))
    await click(await at('.project .offer button'))
    check('a short window puts the terminal away for the preview', await until(`${frame} && (${hiddenNow})`))
    await click(await button('Back'))
    check('and the program runs on', await until(`${row('serve')}?.textContent.includes('Running')`) && (await ran()) === 1)
    await size(1320, 840); await shot('project-list-dark')
    await js(`document.documentElement.dataset.theme = 'light'`); await shot('project-list-light')

    await click(await at('.project input')); await type('evil.com:80'); await key('Enter')
    check('an address elsewhere is refused', await until(`document.querySelector('.project [role=alert]')`) && !(await js(`return !!${frame}`)))
    await js(`document.querySelector('.project input').select()`)
    await type(address.slice('http://'.length)); await key('Enter')
    check('a local address typed in is previewed', await until(frame) && (await js(`return decodeURIComponent(${frame}.src)`)).includes(`src="${address}"`))
    await key('k', 2); await type('note 7'); await key('Enter')
    await open()
    check('it is still there after reading a note', await until(frame) && (await ran()) === 1)

    await load()
    await setUp()
    await open()
    await js(`window.__mock.broken = true; window.__mock.write('package.json', '{}')`)
    check('a list that can\'t be read says so', await until(`/Couldn’t read this folder’s scripts\./.test(document.querySelector('.project')?.textContent)`))
    await js(`window.__mock.broken = false; window.__mock.write('package.json', '{ }')`)
    await until(row('serve'))
    check('nothing is previewed or run after a restart', await until(row('serve')) && !(await js(`return !!${frame}`)) && (await ran()) === 0)

    await js(`[...document.querySelectorAll('.project li button')].at(-1).click()`)
    await until(`!!document.querySelector('dialog[open] #trust-title') && !document.querySelector('dialog[open] button:disabled')`)
    await click(await button('Yes, I trust it'))
    check('a subfolder\'s script has its folder in the tab\'s name', await until(`[...document.querySelectorAll('.terminal [role=tab]')].some((t) => t.textContent.includes('npm serve (we\uFFFDb)'))`), await js(`return [...document.querySelectorAll('.terminal [role=tab]')].map((t) => t.textContent).join()`))
  } finally {
    server.closeAllConnections()
    server.close()
  }
}
