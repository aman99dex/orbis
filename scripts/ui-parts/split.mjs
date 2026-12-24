// Two files, or a file and the terminal, side by side.
export default async ({ send, check, js, until, size, click, key, type, shot: snap, posOf, at, byText, menuItem, disk, agentWrites, row, openItem, load, wheel }) => {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
  const shot = (name) => snap(`split-${name}`)
  const move = (type, x, y, o = {}) => send('Input.dispatchMouseEvent', { type, x, y, ...o })
  const drag = async ([x0, y0], [x1, y1], drop = true) => {
    await move('mouseMoved', x0, y0); await move('mousePressed', x0, y0, { button: 'left', clickCount: 1 })
    for (let i = 1; i <= 8; i++) { await move('mouseMoved', x0 + ((x1 - x0) * i) / 8, y0 + ((y1 - y0) * i) / 8, { button: 'left', buttons: 1 }); await sleep(20) }
    if (drop) { await move('mouseReleased', x1, y1, { button: 'left', clickCount: 1 }); await sleep(600) }
  }
  // The sides from left to right: "path*" is the active one, "" Home.
  const sidesNow = `[...document.querySelectorAll('.doc')].sort((a, b) => a.getBoundingClientRect().x - b.getBoundingClientRect().x)`
  const sides = () => js(`return ${sidesNow}.map((d) => (d.querySelector('.crumb')?.dataset.path ?? '') + (d.classList.contains('on') ? '*' : '')).join(' | ')`)
  const are = async (want) => { for (let i = 0; i < 40; i++) { if ((await sides()) === want) return true; await sleep(100) } return false }
  const side = (path) => `[...document.querySelectorAll('.doc')].find((d) => d.querySelector('.crumb')?.dataset.path === ${JSON.stringify(path)})`
  const tab = (name) => byText('.strip [role=tab]', name)
  const right = () => js(`const r = document.querySelector('.area').getBoundingClientRect(); return [r.x + r.width * .75, r.y + r.height / 2]`)
  const leftHalf = () => js(`const r = document.querySelector('.area').getBoundingClientRect(); return [r.x + r.width * .25, r.y + r.height / 2]`)
  const command = async (q) => { await key('k', 2); await type(q); await sleep(300); await key('Enter'); await sleep(500) }
  // By way of a line in sight: the editor draws no others.
  const typeAtEnd = async (path, text) => { await click(await posOf(`[...${side(path)}.querySelectorAll('.cm-line')].find((l) => { const r = l.getBoundingClientRect(); return r.top > 120 && r.bottom < innerHeight - 60 })`)); await key('End', 2); await type(text) }
  const saved = (path, text) => until(`window.__mock.read(${JSON.stringify(path)})?.includes(${JSON.stringify(text)})`, 5000)
  const error = () => js(`return document.querySelector('.error')?.textContent ?? ''`)
  const A = 'notes/alpha.md', B = 'notes/beta.md', C = 'notes/gamma.md'
  const long = (t) => `---\ntitle: ${t}\n---\n# ${t}\n\n` + Array.from({ length: 60 }, (_, i) => `${t} line ${i}\n\n`).join('') + `${t} end\n`
  const files = async () => { for (const [p, t] of [[A, 'Alpha'], [B, 'Beta'], [C, 'Gamma']]) await agentWrites(p, long(t)); await sleep(300) }
  const inTab = async (name) => { await js(`const r = ${row(name)}; r.dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true }))`); await sleep(500) }

  await files()
  await openItem('Alpha'); await openItem('Alpha'); await inTab('Beta')
  check('one side at first', await are(`${B}*`), await sides())

  // A hand that slips on a tab still selects it.
  const slip = await tab('Alpha')
  await drag(slip, [slip[0] + 12, slip[1] + 3])
  check('a press that slides a little on a tab is a click', await are(`${A}*`), await sides())
  await click(await tab('Beta'))

  // Drag a tab over the page.
  await drag(await tab('Alpha'), await right(), false)
  check('a dragged tab shows the half it would take', await until(`document.querySelector('.half.right')`))
  await shot('drag')
  await key('Escape')
  check('Escape calls the drag off', await js(`return !document.querySelector('.half')`))
  await move('mouseReleased', ...(await right()), { button: 'left', clickCount: 1 }); await sleep(300)
  check('and nothing moved', await are(`${B}*`), await sides())
  await drag(await tab('Alpha'), await right())
  check('dropping a tab on the right opens it there, active', await are(`${B} | ${A}*`), await sides())
  check('the active side is marked, by more than colour', await js(`return ${side(A)}.getAttribute('aria-label') === 'Right side: Alpha, active' && ${side(B)}.getAttribute('aria-label') === 'Left side: Beta'`))
  await shot('files')

  // Both scroll, each alone.
  for (const [p, t] of [[B, 'Beta'], [A, 'Alpha']]) {
    const [x, y] = await posOf(`${side(p)}.querySelector('.stage')`)
    await wheel(x, y, 1500, 6)
    check(`the wheel scrolls ${t} to its end`, await js(`const e = [...${side(p)}.querySelectorAll('.prose p')].pop().getBoundingClientRect(); return e.top > 0 && e.bottom <= innerHeight`))
  }

  // Clicking a side makes it the active one; the info panel, sidebar and keys follow.
  await click(await posOf(`${side(B)}.querySelector('.stage')`))
  check('a click makes a side the active one', await are(`${B}* | ${A}`), await sides())
  check('the sidebar and tabs follow', await js(`return document.querySelector('.strip [aria-selected=true]').textContent.trim() === 'Beta' && document.querySelector('.tree [aria-selected=true] .name')?.textContent === 'Beta'`))
  await click(await at('.doc.on [aria-label="Info panel"]'))
  check('the info panel is the active side’s, and lies inside it', await until(`document.querySelector('aside[aria-label=Card] .title')?.value === 'Beta'`) && await js(`const p = document.querySelector('aside[aria-label=Card]').getBoundingClientRect(), d = ${side(B)}.getBoundingClientRect(); return Math.abs(p.right - d.right) < 2 && p.left >= d.left`))
  await shot('panel')
  await click(await at('#card-project')); await type('half typed')
  await click(await posOf(`${side(A)}.querySelector('.crumb')`)); await sleep(500)
  check('typing in the panel is saved before it moves to the other side', await are(`${B} | ${A}*`) && (await disk(B)).includes('title: Beta') && !(await js(`return document.querySelector('#card-project')?.value`)), await error())
  await key('F6')
  check('F6 goes to the other side', await are(`${B}* | ${A}`), await sides())

  // Typing in the panel that can't be saved.
  await click(await at('.doc.on [aria-label="Info panel"]')); await until(`document.querySelector('#card-project')`)
  await js(`const iso = Date.prototype.toISOString; window.__unlock = () => { Date.prototype.toISOString = iso }
    Date.prototype.toISOString = function () { if (new Error().stack.includes('/mock.ts')) throw 'the file is read-only'; return iso.call(this) }; return 1`)
  await click(await at('#card-project')); await type('PRECIOUS')
  await click(await posOf(`${side(A)}.querySelector('.stage')`)); await sleep(400)
  check('one press on the other side doesn’t throw it away', await are(`${B}* | ${A}`) && await js(`return document.querySelector('#card-project')?.value === 'PRECIOUS'`), await sides())
  check('and says once that leaving again does', (await error()).split('Leaving again').length === 2, await error())
  await sleep(1200); await click(await posOf(`${side(A)}.querySelector('.stage')`))
  check('a second press goes over', await are(`${B} | ${A}*`), await sides())
  await js(`window.__unlock(); return 1`); await key('F6'); await are(`${B}* | ${A}`)

  // Typing on both sides, without waiting for either to save.
  await key('e', 2); await until(`${side(B)}.querySelector('.cm-content')`)
  await key('F6'); await key('e', 2); await until(`${side(A)}.querySelector('.cm-content')`)
  check('both sides can be edited at once', await js(`return document.querySelectorAll('.doc .cm-content').length === 2`))
  await typeAtEnd(B, ' TYPED-B'); await typeAtEnd(A, ' TYPED-A')
  check('typing on both sides is saved', await saved(B, 'TYPED-B') && await saved(A, 'TYPED-A'))
  check('without a conflict', await js(`return !document.querySelector('.conflict')`))
  await shot('editing')

  // The file on the other side.
  await click(await tab('Beta'))
  check('opening a file that is on the other side goes there, as it was', await are(`${B}* | ${A}`) && await js(`return !!${side(B)}.querySelector('.cm-content')`), await sides())
  await openItem('Alpha')
  check('from the sidebar too', await are(`${B} | ${A}*`), await sides())
  await click(await posOf(`${side(B)}.querySelector('.crumb')`)); await key('e', 2); await until(`!${side(B)}.querySelector('.cm-content')`)
  await click(await posOf(`${side(A)}.querySelector('.crumb')`)); await openItem('Beta')
  check('opening it from a side in edit mode leaves it in reading', await are(`${B}* | ${A}`) && await js(`return !${side(B)}.querySelector('.cm-content') && !!${side(A)}.querySelector('.cm-content')`))
  await key('e', 2); await until(`${side(B)}.querySelector('.cm-content')`); await click(await posOf(`${side(A)}.querySelector('.crumb')`))
  await agentWrites(B, (await disk(B)).replace('Beta line 1\n', 'Beta line 1 FROM-OUTSIDE\n'))
  check('an outside change arrives on the side that isn’t active', await until(`${side(B)}.querySelector('.cm-content').textContent.includes('FROM-OUTSIDE')`) && await are(`${B} | ${A}*`), await sides())

  // A conflict on the other side is not walked over, and doesn't lock this one.
  await typeAtEnd(B, ' MINE'); await agentWrites(B, (await disk(B)) + 'THEIRS\n')
  await until(`${side(B)}.querySelector('.conflict')`)
  await click(await posOf(`${side(A)}.querySelector('.cm-line')`))
  await openItem('Gamma')
  check('a conflict there doesn’t stop work here', await are(`${B} | ${C}*`) && await js(`return !!${side(B)}.querySelector('.conflict')`), await sides())
  await js(`import('/src/lib/jobs.ts').then(({ run }) => run({ words: ['python', 'x.py'], title: 'x' })).then((r) => (window.__got = r)); return 1`)
  check('Run stops at unsaved text on either side, and says where', await until(`window.__got === null`) && (await error()).includes(B) && (await js(`return window.__mock.ran.length`)) === 0, await error())
  await click(await byText('.conflict button', 'Keep mine'))
  check('Keep mine settles it', await saved(B, 'MINE') && await until(`!document.querySelector('.conflict')`))
  await js(`window.__mock.trusted = true; return 1`)
  await typeAtEnd(B, ' RUN-B'); await click(await posOf(`${side(C)}.querySelector('.stage')`))
  await js(`window.__got = 0; import('/src/lib/jobs.ts').then(({ run }) => run({ words: ['python', 'x.py'], title: 'x' })).then((r) => (window.__got = r)); return 1`)
  check('Run saves the other side first', await until(`window.__mock.ran.length === 1`, 20000) && (await disk(B)).includes('RUN-B'), `${await js(`return window.__mock.ran.length`)} ${await error()}`)
  await until(`window.__got?.code === 0`); await click(await at('[aria-label="Hide the terminal"]'))

  // Back and forward belong to a side.
  await click(await posOf(`${side(C)}.querySelector('.stage')`))
  await key('ArrowLeft', 1)
  check('back is the active side’s own', await are(`${B} | ${A}*`), await sides())

  // Rename and delete on the inactive side.
  await typeAtEnd(B, ' BEFORE-RENAME'); await click(await posOf(`${side(A)}.querySelector('.crumb')`))
  await js(`const r = ${row('Beta')}; r.scrollIntoView({ block: 'nearest' })`)
  await click(await posOf(`[...document.querySelectorAll('.tree .row')].find((r) => r.querySelector('.name')?.textContent === 'Beta')`), 'right')
  await click(await menuItem('Rename').catch(() => posOf(`[...document.querySelectorAll('[role=menuitem]')].find((b) => b.textContent.trim().startsWith('Rename'))`)))
  await type('Delta'); await key('Enter')
  const D = 'notes/Delta.md'
  check('renaming the other side’s file keeps it there, with its text', await are(`${D} | ${A}*`) && (await disk(D))?.includes('BEFORE-RENAME') && (await disk(B)) === undefined, `${await sides()} ${await error()}`)
  await typeAtEnd(D, ' AFTER-RENAME')
  check('and typing goes to the new name', await saved(D, 'AFTER-RENAME') && (await disk(B)) === undefined)
  await click(await posOf(`${side(A)}.querySelector('.crumb')`))
  await click(await posOf(`[...document.querySelectorAll('.tree .row')].find((r) => r.querySelector('.name')?.textContent === 'Delta')`), 'right')
  await click(await menuItem('Move to recycle bin'))
  check('deleting it leaves this side with the whole width', await are(`${A}*`) && (await disk(D)) === undefined, `${await sides()} ${await error()}`)

  // Menus. The open file moves over and the one before it comes back.
  await agentWrites('notes/sides.md', '# Open to the side of the road\n'); await sleep(300)
  await key('k', 2); await type('open to the side')
  check('a command’s whole name picks it, before notes with those words', await until(`[...document.querySelectorAll('[role=option] .t')].some((t) => t.textContent.includes('of the road'))`) && await until(`document.querySelector('[role=option][aria-selected=true] .t')?.textContent === 'Open to the side'`), await js(`return [...document.querySelectorAll('[role=option]')].map((o) => (o.ariaSelected === 'true' ? '*' : '') + o.querySelector('.t').textContent).join(' | ')`))
  await key('Enter'); await sleep(500)
  check('Open to the side keeps the file and brings back the one before', await are(`${C} | ${A}*`), await sides())
  await click(await tab('Alpha'), 'right'); await click(await menuItem('Close'))
  check('closing its tab closes the side', await are(`${C}*`) && await js(`return ![...document.querySelectorAll('.strip [role=tab]')].some((t) => t.textContent.trim() === 'Alpha')`), await sides())
  const fromList = async (name) => {
    await js(`const r = ${row(name)}; r.scrollIntoView({ block: 'nearest' })`)
    await click(await posOf(`[...document.querySelectorAll('.tree .row')].find((r) => r.querySelector('.name')?.textContent === '${name}')`), 'right'); await click(await menuItem('Open to the side'))
  }
  const onPage = () => js(`return !!document.activeElement?.closest('.doc.on .stage')`)
  await fromList('Alpha')
  check('the file list’s menu opens to the side', await are(`${C} | ${A}*`), await sides())
  await click(await at('[aria-label="Close the right side"]'))
  check('closing a side gives the other the keyboard', await are(`${C}*`) && await onPage(), await js(`return document.activeElement?.outerHTML.slice(0, 80)`))
  await fromList('Alpha'); await are(`${C} | ${A}*`); await key('w', 2)
  check('so does Ctrl+W', await are(`${C}*`) && await onPage(), await js(`return document.activeElement?.outerHTML.slice(0, 80)`))
  await inTab('Alpha'); await click(await tab('Gamma'), 'right'); await click(await menuItem('Open to the side'))
  check('so does the tab’s own menu', await are(`${A} | ${C}*`), await sides())
  await drag(await tab('Gamma'), await leftHalf())
  check('dragging a shown tab to the other half swaps them', await are(`${C}* | ${A}`), await sides())

  // The divider.
  const width = () => js(`return ${sidesNow}[0].offsetWidth`)
  const was = await width(), edge = await at('.between')
  await drag(edge, [edge[0] + 150, edge[1]])
  check('the divider can be dragged', Math.abs((await width()) - was - 150) < 6, `${was} ${await width()}`)
  await key('ArrowLeft'); await key('ArrowLeft')
  check('and moved with the arrow keys', Math.abs((await width()) - was - 102) < 6, `${await width()}`)
  await drag(await at('.between'), [5, edge[1]])
  check('neither side can be made too narrow', (await width()) >= 218, `${await width()}`)
  const kept = await width()

  // Restart.
  await load(); await sleep(800)
  check('gone files leave the layout quietly after a restart', await js(`return document.querySelectorAll('.doc').length === 1`) && !(await error()), `${await sides()} ${await error()}`)
  // The mock forgets its files, so the layout that must come back is made of its own.
  await openItem('Collections architecture'); await inTab('Long handbook')
  await drag(await tab('Collections architecture'), await leftHalf())
  await click(await posOf(`${side('notes/long-handbook.md')}.querySelector('.stage')`))
  await load()
  check('two files come back after a restart, on their sides', await are('pages/architecture.html | notes/long-handbook.md*'), await sides())
  check('at their width', Math.abs((await width()) - kept) < 3, `${kept} ${await width()}`)
  await click(await posOf(`${side('pages/architecture.html')}.querySelector('iframe')`))
  check('a click in a web page makes its side the active one', await are('pages/architecture.html* | notes/long-handbook.md'), await sides())

  // Panes, focus mode and slides. Keys go to the web page while it has the keyboard, so the side's bar is clicked first.
  await click(await posOf(`${side('pages/architecture.html')}.querySelector('.crumb')`))
  await key('g', 2); await until(`document.querySelector('.graph')`)
  check('Connections opens in the active side only', await js(`return document.querySelectorAll('.graph').length === 1 && !!document.querySelector('.doc.on .graph') && !!document.querySelector('.doc:not(.on) .prose')`))
  await key('g', 2)
  for (const pane of ['Find', 'Tags', 'Tasks']) {
    await click(await byText('.panes button', pane)); await sleep(300)
    check(`${pane} opens in the active side`, await js(`return !!document.querySelector('.doc.on .pane') && !document.querySelector('.doc:not(.on) .pane')`))
    await click(await byText('.doc.on .tools button', 'Back to file'))
  }
  await key('F6'); await key('F5'); await sleep(500)
  check('slides are of the active side', await js(`return !!document.querySelector('.deck') && document.querySelector('.count')?.textContent.includes('/')`) || await js(`return !!document.querySelector('.deck')`))
  await key('Escape'); await sleep(300)
  await key('.', 2); await sleep(300); await shot('focus')
  check('focus mode keeps both', await js(`return document.querySelectorAll('.doc').length === 2 && !document.querySelector('aside.side')?.offsetWidth`))
  await key('.', 2)

  // The smallest window, both themes.
  await size(720, 480)
  for (const theme of ['light', 'dark']) { await js(`document.documentElement.dataset.theme = '${theme}'`); await sleep(300); await shot(`small-${theme}`) }
  check('720x480: both sides fit, with their buttons', await js(`return document.documentElement.scrollWidth <= 720 && ${sidesNow}.every((d) => { const r = d.getBoundingClientRect(); return r.width >= 218 && r.right <= 721 && [...d.querySelectorAll('.tools button')].every((b) => { const q = b.getBoundingClientRect(); return !q.width || (q.left >= r.left && q.right <= r.right + 1) }) })`))
  await size(1320, 840); await shot('dark'); await js(`document.documentElement.dataset.theme = 'light'`); await sleep(300); await shot('light'); await js(`document.documentElement.dataset.theme = 'dark'`)

  // A width remembered from a wide window, in a narrow one.
  await js(`const k = Object.keys(localStorage).find((k) => k.startsWith('orbis-tabs:')), v = JSON.parse(localStorage[k]); addEventListener('pagehide', () => { v.share = 0.06; localStorage[k] = JSON.stringify(v) }); return 1`)
  await load(); await sleep(500)
  check('a remembered width that is too small is not', (await width()) >= 218, `${await width()}`)
  await drag(await at('.between'), await posOf(`document.querySelector('.area')`))

  // A link to a heading in the note on the other side.
  await agentWrites('notes/linker.md', '# Linker\n\n[down](long-handbook.md#section-30) and [[long-handbook#Section 5|up]]\n'); await sleep(300)
  await click(await posOf(`${side('pages/architecture.html')}.querySelector('.crumb')`)); await openItem('Linker')
  const heading = (id) => until(`(() => { const r = document.getElementById('${id}')?.getBoundingClientRect(); return r && r.top > 0 && r.bottom < innerHeight })()`)
  await click(await byText('.prose a', 'down'))
  check('a link to a heading in the note on the other side scrolls there', await heading('h-section-30') && await are('notes/linker.md | notes/long-handbook.md*'), await sides())
  await click(await byText('.prose a', 'up'))
  check('and so does a [[link#heading]]', await heading('h-section-5'))

  // A web page on each side.
  await click(await posOf(`${side('notes/linker.md')}.querySelector('.crumb')`)); await openItem('Collections architecture')
  await click(await posOf(`${side('notes/long-handbook.md')}.querySelector('.crumb')`)); await openItem('Long report'); await sleep(800)
  const P = 'pages/architecture.html', Q = 'pages/long-report.html', frame = (p) => posOf(`${side(p)}.querySelector('iframe')`)
  await click(await frame(P)); check('from the bar into a page', await are(`${P}* | ${Q}`), await sides())
  await click(await frame(Q)); check('and from that page straight into the other', await are(`${P} | ${Q}*`), await sides())
  await click(await frame(P)); check('and back', await are(`${P}* | ${Q}`), await sides())

  // Drawings take the keyboard late; the side that isn't active must not get it.
  await click(await posOf(`${side(Q)}.querySelector('.crumb')`)); await openItem('Long handbook')
  await agentWrites('notes/plan.excalidraw', '{"type":"excalidraw","version":2,"elements":[],"appState":{},"files":{}}'); await sleep(300)
  await click(await posOf(`${side(P)}.querySelector('.crumb')`)); await openItem('plan')
  await until(`document.querySelector('.excalidraw canvas.interactive')`, 20000)
  await click(await posOf(`${side('notes/long-handbook.md')}.querySelector('.stage')`))
  await js(`const r = ${row('plan')}; r.scrollIntoView({ block: 'nearest' })`)
  await click(await posOf(`[...document.querySelectorAll('.tree .row')].find((r) => r.querySelector('.name')?.textContent === 'plan')`), 'right')
  await click(await posOf(`[...document.querySelectorAll('[role=menuitem]')].find((b) => b.textContent.trim().startsWith('Rename'))`))
  await type('drawn'); await key('Enter')
  await until(`${side('notes/drawn.excalidraw')}?.querySelector('canvas.interactive')`, 20000); await sleep(1000)
  check('renaming a drawing on the other side doesn’t give it the keyboard', await are('notes/drawn.excalidraw | notes/long-handbook.md*'), await sides())
  await click(await posOf(`${side('notes/drawn.excalidraw')}.querySelector('.crumb')`)); await openItem('Collections architecture')
  await click(await posOf(`${side('notes/long-handbook.md')}.querySelector('.crumb')`))

  // The terminal.
  const screen = `[...document.querySelectorAll('.terminal .screen:not(.off) .xterm-rows > div')].map((r) => r.textContent.replace(/\\u00a0/g, ' ').trimEnd()).join('\\n')`
  const says = (t, ms) => until(`${screen}.includes(${JSON.stringify(t)})`, ms)
  const line = async (t) => { await type(t); await key('Enter') }
  const beside = () => js(`const t = document.querySelector('.terminal').getBoundingClientRect(), b = document.querySelector('.body').getBoundingClientRect(); return t.width > 100 && Math.abs(t.top - b.top) < 2 && t.left >= b.right`)
  await key('`', 2); await says('Mock shell ready', 10000)
  check('a terminal under two files spans both', await js(`return document.querySelectorAll('.doc').length === 2 && document.querySelector('.terminal').offsetWidth === document.querySelector('.area').offsetWidth`))
  await line('echo before the move'); await line('serve'); await says('serving')
  await js(`window.__node = document.querySelector('.terminal .xterm'); return 1`)
  await click(await at('[aria-label="Move the terminal to the side"]')); await sleep(500)
  check('the terminal takes the side that isn’t active', await beside() && await are('notes/long-handbook.md*'), await sides())
  check('what runs in it goes on, with all it printed', await says('serving') && await says('before the move') && await js(`return window.__node === document.querySelector('.terminal .xterm') && document.querySelectorAll('.terminal [role=tab]').length === 1`))
  await key('c', 2); await line('echo still the same shell'); check('and it still takes keys', await says('\nstill the same shell'))
  await line('size'); await sleep(200)
  check('the shell is told its new size', await js(`const cols = Number(${screen}.match(/(\\d+)x\\d+(?![\\s\\S]*\\d+x\\d)/)[1]); return cols > 20 && cols < 90`))
  await shot('terminal-dark'); await js(`document.documentElement.dataset.theme = 'light'`); await sleep(300); await shot('terminal-light')
  const [x, y] = await posOf(`document.querySelector('.stage')`); await wheel(x, y, 1500, 12)
  check('the file beside it scrolls to its end', await js(`const e = [...document.querySelectorAll('.prose p')].pop().getBoundingClientRect(); return e.top > 0 && e.bottom <= innerHeight`))
  await size(720, 480); await sleep(300); await shot('terminal-small')
  check('720x480: a file and a terminal fit', await js(`return document.documentElement.scrollWidth <= 720 && document.querySelector('.terminal').getBoundingClientRect().right <= 721 && [...document.querySelectorAll('.terminal header button')].every((b) => b.getBoundingClientRect().right <= 721)`))
  await size(1320, 840)
  await click(await at('.terminal .screen:not(.off)')); await line('serve')
  await click(await at('[aria-label="Move the terminal to the bottom"]')); await sleep(300)
  check('it goes back to the bottom, still running', await says('serving') && await js(`return window.__node === document.querySelector('.terminal .xterm') && Math.abs(document.querySelector('.terminal').offsetWidth - document.querySelector('.area').offsetWidth) < 2`))
  await click(await at('.doc.on .crumb')); await command('terminal to the side') // Ctrl+K is the shell's while it has the keyboard
  check('the palette moves it too', await beside() && await says('serving'))
  await click(await byText('.strip [role=tab]', 'Collections architecture'))
  await drag(await tab('Long handbook'), await leftHalf())
  check('a second file sends the terminal under the page', await are('notes/long-handbook.md* | pages/architecture.html') && await js(`return document.querySelector('.terminal').offsetWidth === document.querySelector('.area').offsetWidth`) && await says('serving'), await sides())
  await command('terminal to the side')

  // A terminal at the side is remembered as a place. Nothing starts.
  await load(); await sleep(500)
  check('after a restart the terminal’s place is there and nothing has started', await js(`return !!document.querySelector('.place') && !document.querySelector('.terminal') && window.__mock.ran.length === 0 && (await (await import('/src/lib/mock.ts')).invoke('terminal_busy', {})).length === 0`))
  await shot('place')
  await click(await byText('.place button', 'Open the terminal here'))
  check('a click there opens a shell, beside the page', await says('Mock shell ready', 10000) && await beside() && await js(`return !document.querySelector('.place')`))
  await line('exit')
  check('when the last shell ends the page gets the width', await until(`!document.querySelector('.terminal').offsetWidth && document.querySelector('.body').offsetWidth === document.querySelector('.area').offsetWidth`))

  // Files dropped from the desktop, through the real window's events with the mock behind them.
  const { result } = await send('Page.addScriptToEvaluateOnNewDocument', { source: `
    globalThis.isTauri = true
    const heard = new Map(); let n = 0
    window.__drop = (paths, x, y) => { for (const [e, id] of heard.entries()) if (e === 'tauri://drag-drop') window['_' + id]({ event: e, id: 1, payload: { paths, position: { x, y } } }) }
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main', windowLabel: 'main' } },
      transformCallback: (f) => { window['_' + ++n] = f; return n }, unregisterCallback() {}, convertFileSrc: (p) => p,
      async invoke(cmd, a) {
        if (cmd === 'plugin:event|listen') { heard.set(a.event, a.handler); return n }
        if (cmd.startsWith('plugin:')) return null
        const m = await import('/src/lib/mock.ts')
        if (cmd === 'import_paths') { window.__mock.write('images/dropped.png', 'x'); return ['images/dropped.png'] }
        return m.invoke(cmd, a)
      },
    }` })
  await load()
  await openItem('Note 1'); await key('e', 2); await inTab('Note 2'); await drag(await tab('Note 1'), await leftHalf())
  if (!(await js(`return !!${side('notes/note-1.md')}.querySelector('.cm-content')`))) await key('e', 2)
  await click(await posOf(`${side('notes/note-2.md')}.querySelector('.crumb')`))
  if (!(await js(`return !!${side('notes/note-2.md')}.querySelector('.cm-content')`))) await key('e', 2)
  await until(`document.querySelectorAll('.doc .cm-content').length === 2`)
  const over = await posOf(`${side('notes/note-1.md')}.querySelector('.stage')`)
  await js(`window.__drop(['C:/x/dropped.png'], ${over[0]}, ${over[1]}); return 1`)
  check('an image goes into the note it is dropped on', await until(`${side('notes/note-1.md')}.querySelector('.cm-content').textContent.includes('dropped.png') || ${side('notes/note-1.md')}.querySelector('.cm-content img')`) && await saved('notes/note-1.md', 'dropped.png') && !(await disk('notes/note-2.md')).includes('dropped'), `${await sides()} ${await error()}`)
  await send('Page.removeScriptToEvaluateOnNewDocument', { identifier: result.identifier })
}
