// Windows screen scaling, pretended: 200% on a 1920x1080 screen leaves 960x492 of the page's pixels
// above the taskbar. No real screen is tried here.
export default async ({ send, check, js, until, click, key, type, at, openItem, agentWrites, disk, crumb, load }) => {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
  let turn = false
  const scale = async (by, height = 492) => {
    await send('Emulation.setDeviceMetricsOverride', { width: 960, height, deviceScaleFactor: by, mobile: false })
    // A real change of screen is told to media queries at once; the pretended one only with the next that changes something.
    await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-contrast', value: (turn = !turn) ? 'more' : 'less' }] })
    await sleep(300)
  }
  const sharp = (sel, by) => `(() => { const all = [...document.querySelectorAll(${JSON.stringify(sel)})]; return all.length && all.every((c) => Math.abs(c.width / c.getBoundingClientRect().width - ${by}) < .02) })()`
  const mouse = (type, x, y, buttons = 1) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons, clickCount: 1 })
  const drag = async ([x, y], dx, dy) => { await mouse('mousePressed', x, y); for (let i = 1; i <= 4; i++) await mouse('mouseMoved', x + (dx * i) / 4, y + (dy * i) / 4); await mouse('mouseReleased', x + dx, y + dy, 0); await sleep(300) }
  const palette = async (words) => { await key('k', 2); await type(words); await sleep(300); await key('Enter') }

  // The window goes to a screen with other scaling while something is open: the page keeps its size.
  await scale(1); await load()
  await openItem('Long handbook'); await key('g', 2); await until(`document.querySelector('.rings circle')`)
  await scale(2)
  check('the connections are sharp on the other screen', await until(sharp('.graph canvas', 2)))
  // The first neighbour is a little round the ring from the right.
  const node = await js(`const c = document.querySelector('.graph .canvas').getBoundingClientRect(), o = document.querySelector('.rings circle'), n = (a) => Number(o.getAttribute(a)); return [c.x + n('cx') + n('r') * Math.cos(.35), c.y + n('cy') - n('r') * Math.sin(.35)]`)
  await mouse('mouseMoved', ...node, 0); await click(node)
  check('and a click still finds the dot under it', await until(`document.querySelector('.graph .focus') && document.querySelector('.graph .focus').textContent !== 'Long handbook'`))
  await key('g', 2)

  await key('`', 2); await until(`document.querySelector('.xterm-rows')?.textContent.includes('ready')`, 10000)
  // As many columns as fit: none past the edge, none missing.
  const room = `(() => { const s = document.querySelector('.xterm-screen').getBoundingClientRect(), h = document.querySelector('.xterm').getBoundingClientRect(); return h.right - s.right })()`
  for (const by of [1.25, 1, 1.5, 2]) { await scale(by); check(`the terminal fills its width at ${by * 100}%`, await until(`${room} >= 0 && ${room} < 30`), `${await js(`return ${room}`)} left`) }
  await key('`', 2)

  await palette('Open to the side'); await until(`document.querySelector('[role=separator]')`)
  const edge = await at('[role=separator]')
  await drag(edge, 60, 0)
  check('the divider follows the hand', Math.abs((await at('[role=separator]'))[0] - edge[0] - 60) < 2, `${edge[0]} to ${(await at('[role=separator]'))[0]}`)
  await palette('Close this side'); await sleep(300)

  await scale(1, 672) // under 500 high it has its layout for phones
  await palette('New drawing')
  await until(`document.querySelector('.excalidraw canvas')`, 30000); await until(sharp('.excalidraw canvas', 1))
  await scale(2, 672)
  check('a drawing is sharp on the other screen', await until(sharp('.excalidraw canvas', 2)))
  const file = await crumb(), centre = await at('.excalidraw canvas.interactive')
  await key('r'); await drag(centre, 120, 60)
  const drawn = await until(`JSON.parse(window.__mock.read(${JSON.stringify(file)})).elements.some((e) => e.type === 'rectangle' && Math.abs(e.width - 120) < 2 && Math.abs(e.height - 60) < 2)`)
  check('and a shape is as large as it was drawn', drawn, drawn ? '' : (await disk(file)).slice(0, 300))

  // The presenter view, in the room it has at 200%.
  await agentWrites('notes/talk.md', '# Talk\n\nNote: say this\n\n---\n\n# Two\n'); await sleep(400)
  await scale(2, 420)
  await palette('Talk'); await sleep(400); await key('F5'); await until(`document.querySelector('.deck .slide')`)
  await js(`const f = document.createElement('iframe'); f.id = 'pv'; f.src = location.pathname + '#presenter'; f.style.cssText = 'position:fixed;inset:0;width:100%;height:100%;z-index:99;border:0'; document.body.append(f)`)
  check('the presenter view leaves room to read the notes', await until(`(() => { const t = document.querySelector('#pv').contentDocument?.querySelector('.current .slide') && document.querySelector('#pv').contentDocument.querySelector('.notes .text'); return t && t.innerText.includes('say this') && t.clientHeight >= 80 })()`, 10000), await js(`return document.querySelector('#pv').contentDocument.querySelector('.notes .text')?.clientHeight`))

  const ua = await js(`return navigator.userAgent`)
  await send('Emulation.setUserAgentOverride', { userAgent: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15' })
  await scale(1); await load()
  await openItem('blank.pdf'); await until(sharp('.pdf canvas', 1), 8000)
  await scale(2)
  check('the PDF pages on Linux are sharp on the other screen', await until(sharp('.pdf canvas', 2)))
  await send('Emulation.setUserAgentOverride', { userAgent: ua })
}
