// Drawings: real drags and keys on the Excalidraw canvas, with the app's CSP in force.
import { readFileSync } from 'node:fs'

export default async ({ send, check, js, until, click, key, type, shot, at, button, menuItem, crumb, disk, agentWrites, row, openItem, posOf, load, size }) => {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
  // The dev server has no CSP, so add the shipped one: a violation here would break the real app.
  const csp = JSON.parse(readFileSync(new URL('../../src-tauri/tauri.conf.json', import.meta.url))).app.security.csp
  const arm = () => js(`window.__csp = []; addEventListener('securitypolicyviolation', (e) => __csp.push(e.effectiveDirective + ' ' + e.blockedURI))
    document.head.appendChild(Object.assign(document.createElement('meta'), { httpEquiv: 'Content-Security-Policy', content: ${JSON.stringify(csp)} }))`)
  const violations = []
  const offline = async () => violations.push(...await js(`return [...__csp, ...performance.getEntriesByType('resource').map((r) => r.name).filter((n) => !n.startsWith(location.origin) && !/^(data|blob):/.test(n))]`))

  const drag = async (x1, y1, x2, y2, rest = 400) => {
    const m = (t, x, y, extra = {}) => send('Input.dispatchMouseEvent', { type: t, x, y, button: 'left', buttons: t === 'mouseReleased' ? 0 : 1, clickCount: 1, ...extra })
    await m('mouseMoved', x1, y1, { buttons: 0 }); await m('mousePressed', x1, y1)
    for (let i = 1; i <= 8; i++) { await m('mouseMoved', x1 + ((x2 - x1) * i) / 8, y1 + ((y2 - y1) * i) / 8); await sleep(20) }
    await m('mouseReleased', x2, y2); await sleep(rest)
  }
  const ready = () => until(`document.querySelector('.excalidraw canvas.interactive')`, 30000)
  const centre = () => at('.excalidraw canvas.interactive')
  const shapes = async (p) => (JSON.parse((await disk(p)) ?? '{}').elements ?? []).map((e) => e.type)
  const saved = (p, expr) => until(`(() => { const d = JSON.parse(window.__mock.read(${JSON.stringify(p)})); return ${expr} })()`, 6000)

  await arm()
  await click(await at('.new')); await click(await menuItem('Drawing'))
  check('New > Drawing opens a canvas', await ready() && (await crumb()).endsWith('.excalidraw'), await crumb())
  const made = await crumb()
  const empty = await disk(made)
  let [x, y] = await centre()
  await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x, y, deltaX: 40, deltaY: 200 }); await sleep(1200)
  check('opening and panning do not rewrite the file', (await disk(made)) === empty)

  await click([x + 200, y + 150]) // focus, on empty canvas
  check('a drawing gets the whole width: the info panel starts closed', await js(`return !document.querySelector('aside[aria-label="Card"]') && document.querySelector('.excal').clientWidth > 1000`))
  await key('r')
  check('the tools panel cuts nothing off and shows no wide scrollbars', await js(`const p = document.querySelector('.App-menu__left'); if (!p) return false; p.scrollLeft = 50; const edge = p.getBoundingClientRect().left + p.clientWidth; return getComputedStyle(p).overflowX === 'hidden' && p.offsetWidth - p.clientWidth < 10 && [...p.querySelectorAll('button')].every((b) => b.getBoundingClientRect().right <= edge)`), await js(`const p = document.querySelector('.App-menu__left'); return [p?.scrollWidth, p?.clientWidth, p?.offsetWidth].join()`))
  await drag(x - 120, y - 100, x + 60, y + 20)
  check('a dragged rectangle is saved', await saved(made, `d.elements.some((e) => e.type === 'rectangle' && e.width > 150)`), (await shapes(made)).join())
  await key('t'); await click([x + 120, y + 100]); await type('zebrafish pipeline'); await key('Escape')
  check('typed text is saved', await saved(made, `d.elements.some((e) => e.type === 'text' && e.text === 'zebrafish pipeline')`), (await shapes(made)).join())
  await shot('drawing')

  await key('z', 2); await sleep(1200)
  const undone = (await shapes(made)).length
  await key('z', 10); await sleep(1200) // Ctrl+Shift+Z
  check('Ctrl+Z is still Excalidraw\'s', undone < 2, `${undone} shapes after undo, ${(await shapes(made)).length} after redo`)
  await key('a', 2); await key('g', 2); await sleep(1200)
  check('Ctrl+G groups and does not leave the canvas', (await crumb()) === made && await saved(made, `d.elements.length && d.elements.every((e) => e.groupIds.length)`))
  await key('k', 2)
  check('Ctrl+K opens the palette from the canvas', await until(`document.activeElement?.getAttribute('role') === 'combobox'`))
  await key('Escape')

  // Leaving right after a drag keeps it.
  await click([x + 250, y + 180]); await key('o'); await drag(x - 120, y + 80, x, y + 180)
  await key('w', 2); await sleep(500)
  check('Ctrl+W right after drawing saves, then closes', (await shapes(made)).includes('ellipse') && (await crumb()) !== made, (await shapes(made)).join())

  await openItem('untitled')
  await ready(); await sleep(1500)
  const kept = await disk(made)
  check('reopened: everything is still there, and nothing was rewritten', (await shapes(made)).length >= 3 && kept === (await disk(made)))
  ;[x, y] = await centre()

  // An agent edits a clean drawing: it shows up. Then one that collides with unsaved work.
  const theirs = (n) => JSON.stringify({ type: 'excalidraw', elements: [{ type: 'rectangle', id: 'agent' + n, x: 0, y: 0, width: 220, height: 90, label: { text: 'Agent ' + n } }] })
  await agentWrites(made, theirs(1)); await sleep(1500)
  check('an agent\'s change to a clean drawing loads without rewriting it', !(await js(`return !!document.querySelector('.conflict')`)) && (await disk(made)) === theirs(1))
  await shot('drawing-agent')
  await click([x + 250, y + 180]); await key('r'); await drag(x + 80, y + 80, x + 200, y + 160, 0)
  await agentWrites(made, theirs(2)); await sleep(1500)
  check('a clash shows Keep mine / Load theirs and keeps their file', await until(`document.querySelector('.conflict')`) && (await disk(made)) === theirs(2))
  await key('w', 2); await sleep(400)
  check('a drawing in conflict cannot be closed', (await crumb()) === made)
  await click(await button('Keep mine')); await sleep(900)
  check('Keep mine writes my shapes', (await shapes(made)).length >= 2 && !(await disk(made)).includes('Agent 2'), (await shapes(made)).join())
  await click([x + 250, y + 180]); await key('r'); await drag(x - 120, y - 180, x, y - 100, 0)
  await agentWrites(made, theirs(3)); await sleep(1500)
  await click(await button('Load theirs')); await sleep(900)
  check('Load theirs shows theirs and leaves the file alone', !(await js(`return !!document.querySelector('.conflict')`)) && (await disk(made)) === theirs(3))

  // Exports, from the canvas's own menu.
  const fromMenu = async (text) => { await click(await at('.excalidraw .main-menu-trigger')); await click(await posOf(`[...document.querySelectorAll('.excalidraw .dropdown-menu-item')].find((e) => e.textContent.trim() === ${JSON.stringify(text)})`)) }
  await fromMenu('Export SVG')
  check('Export SVG writes a picture next to the drawing', await until(`window.__mock.read(${JSON.stringify(made.replace('.excalidraw', '.svg'))})?.includes('<svg')`, 15000))
  await fromMenu('Export PNG')
  check('Export PNG writes a picture next to the drawing', await until(`window.__mock.read(${JSON.stringify(made.replace('.excalidraw', '.png'))})?.includes('PNG')`, 15000))
  await fromMenu('Copy as PNG'); await sleep(800)
  check('Copy as PNG answers', await js(`return !!document.querySelector('.wrap .status')?.textContent.includes('Copied') || !!document.querySelector('.error')`), await js(`return document.querySelector('.error')?.textContent ?? ''`))

  // Embedded in a note.
  await agentWrites('notes/with-drawing.md', `---\ntitle: With drawing\n---\n![[${made.split('/').pop()}]]\n\n![plain link](../${made})\n`); await sleep(500)
  await key('k', 2); await type('With drawing'); await key('Enter'); await sleep(600)
  check('a note shows the drawing as a picture, both ways of embedding', await until(`[...document.querySelectorAll('.prose a.drawing img')].filter((i) => i.complete && i.naturalWidth > 50).length === 2`, 15000))
  const first = await js(`return document.querySelector('.prose a.drawing img')?.src`)
  await agentWrites(made, theirs(4))
  check('the picture follows the drawing', await until(`document.querySelector('.prose a.drawing img')?.src !== ${JSON.stringify(first)}`, 8000))
  await shot('drawing-embed')
  await click(await posOf(`document.querySelector('.prose a.drawing img')`))
  check('clicking the picture opens the drawing', await ready() && (await crumb()) === made, await crumb())

  // Broken JSON is shown, never written.
  await agentWrites('artifacts/broken.excalidraw', '{"type": "excalidraw", "elements": [')
  await sleep(400); await key('k', 2); await type('broken'); await key('Enter'); await sleep(600)
  check('broken JSON says so', await until(`document.querySelector('.broken')`, 15000))
  await click(await at('.broken')); await key('r'); await sleep(1000)
  check('and the file is left alone', (await disk('artifacts/broken.excalidraw')) === '{"type": "excalidraw", "elements": [')

  // Theme.
  await openItem('untitled'); await ready()
  await click(await at('.gear')); await click(await button('Dark')); await key('Escape')
  check('the canvas follows the dark theme', await until(`document.querySelector('.excalidraw.theme--dark')`))
  await click(await at('.excalidraw .main-menu-trigger')); await sleep(400)
  const menu = await js(`return document.querySelector('.excalidraw .dropdown-menu-container')?.textContent ?? ''`)
  check('the menu offers nothing that needs the network or its own files', !!menu && !/Open|Save|collab|GitHub|Follow|Discord|Sign/i.test(menu), menu)
  await shot('drawing-dark')
  await key('Escape')
  await size(720, 480); await sleep(600)
  await shot('drawing-small')
  await size(1320, 840)

  await offline()
  // Excalidraw lists a CDN fallback after each local font, and one library probes eval: the CSP blocks both.
  const bad = [...new Set(violations)].filter((v) => !/^(font-src )?https:\/\/esm\.sh\/|^script-src eval$/.test(v))
  check('nothing left the app, and the CSP blocked only the known fallbacks', bad.length === 0, bad.slice(0, 6).join(' | '))
}
