// Getting around: pinned files, back and forward, moving files and folders, renaming and deleting folders, duplicates.
export default async ({ send, check, js, until, click, key, type, shot, at, button, menuItem, disk, agentWrites, openItem, posOf, crumb, load }) => {
  const rowAt = (name) => posOf(`[...document.querySelectorAll('.tree .row')].find(r => r.querySelector('.name')?.textContent === ${JSON.stringify(name)})`)
  const names = () => js(`return [...document.querySelectorAll('.tree .row')].map(r => r.querySelector('.name')?.textContent)`)
  const rowMenu = async (name) => { await click(await rowAt(name), 'right'); await until(`document.querySelector('.menu.float')`) }
  const is = async (path) => { await until(`document.querySelector('.crumb')?.dataset.path === ${JSON.stringify(path)}`); return (await crumb()) === path }
  const gone = (p) => until(`window.__mock.read(${JSON.stringify(p)}) === undefined`)
  const there = (p) => until(`window.__mock.read(${JSON.stringify(p)}) !== undefined`)
  const mouse = (type, [x, y], more = {}) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, ...more })
  const lift = async (from, to) => {
    await mouse('mousePressed', from)
    for (const i of [0.5, 1]) await mouse('mouseMoved', [from[0] + (to[0] - from[0]) * i, from[1] + (to[1] - from[1]) * i]) // few: a slow headless browser takes seconds for each
  }
  const drop = async (to) => { await mouse('mouseReleased', to); await new Promise((r) => setTimeout(r, 300)) }
  const theme = (t) => js(`document.documentElement.dataset.theme = ${JSON.stringify(t)}`)

  const setUp = async () => { // the mock vault is in memory, so a reload needs it again
    await agentWrites('Alpha/first.md', '# First\n\nSee [[second]].\n')
    await agentWrites('Alpha/second.md', '# Second\n\nBody.\n')
    await agentWrites('Beta/third.md', '# Third\n\nBody.\n')
    await until(`[...document.querySelectorAll('.tree .row .name')].some(n => n.textContent === 'Third')`)
  }
  await setUp()
  await click(await rowAt('Notes'))

  // Pins.
  await rowMenu('Second'); await click(await menuItem('Pin'))
  check('Pin puts the file under Pinned, at the top', (await names()).slice(0, 2).join() === 'Pinned,Second', (await names()).slice(0, 4).join())
  await openItem('First')
  await key('k', 2); await type('pin this file'); await key('Enter')
  check('the palette pins the open file', (await names()).slice(0, 3).join() === 'Pinned,Second,First', (await names()).slice(0, 4).join())
  await click(await rowAt('Second'))
  check('a pinned row opens the file and stays selected', (await is('Alpha/second.md')) && (await js(`return document.querySelector('.row.sel').id.startsWith('row-p:')`)))
  await key('ArrowDown'); await key('Enter')
  check('arrow keys go through the pinned rows', await is('Alpha/first.md'))
  await load(); await setUp(); await until(`document.querySelector('.tree .row .name')?.textContent === 'Pinned'`)
  check('pins are remembered', (await names()).slice(0, 3).join() === 'Pinned,Second,First')

  // Back and forward.
  await openItem('Third'); await is('Beta/third.md')
  await openItem('Long report'); await is('pages/long-report.html')
  await key('ArrowLeft', 1)
  check('Alt+Left goes back', await is('Beta/third.md'), await crumb())
  await key('ArrowRight', 1)
  check('Alt+Right goes forward', await is('pages/long-report.html'), await crumb())
  await click(await at('.nav .back'))
  check('the Back button goes back', await is('Beta/third.md'), await crumb())
  await click(await button('Edit')); await click(await at('.cm-line:last-child')); await type('BEFORE-BACK')
  await key('ArrowRight', 1)
  check('going forward saves what was typed', (await is('pages/long-report.html')) && (await disk('Beta/third.md')).includes('BEFORE-BACK'))
  const [x, y] = await at('.crumb') // not over the HTML page's frame
  for (const [btn, path] of [['back', 'Beta/third.md'], ['forward', 'pages/long-report.html']]) {
    for (const t of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type: t, x, y, button: btn, clickCount: 1 })
    check(`the mouse's ${btn} button works`, await is(path), await crumb())
  }

  // Drag a file onto a folder; links and pins follow.
  await openItem('Second'); await is('Alpha/second.md')
  let from = await rowAt('Third')
  await click(from)
  await is('Beta/third.md')
  from = await rowAt('Second'); let to = await rowAt('Beta')
  await lift(from, to)
  check('the folder under the pointer is highlighted', await until(`document.querySelector('.row.drop .name')?.textContent === 'Beta'`))
  await theme('light'); await shot('drag-light')
  await key('Escape'); await drop(to)
  check('Escape cancels the drag', (await disk('Alpha/second.md')) !== undefined && (await is('Beta/third.md')))
  await theme('dark'); await lift(from, to); await shot('drag-dark'); await key('Escape'); await drop(to); await theme('light')
  await lift(from, to); await drop(to)
  check('dropping moves the file', (await there('Beta/second.md')) && (await gone('Alpha/second.md')))
  check('the pin follows the move', (await names()).slice(0, 3).join() === 'Pinned,Second,First' && (await js(`return localStorage.getItem('orbis-pins:C:\\\\Users\\\\you\\\\Orbis').includes('Beta/second.md')`)))
  await click(await rowAt('Second'))
  check('a plain click still opens a file', await is('Beta/second.md'), await crumb())

  // "Move to…" for the keyboard, with the open note's typed text saved first.
  await click(await button('Edit')); await click(await at('.cm-line:last-child')); await type('BEFORE-MOVE')
  await rowMenu('Second'); await click(await menuItem('Move to…'))
  await click(await menuItem('Alpha'))
  check('Move to… moves the open note and keeps its text', (await there('Alpha/second.md')) && (await disk('Alpha/second.md')).includes('BEFORE-MOVE') && (await is('Alpha/second.md')))
  await agentWrites('Beta/first.md', '# Other first\n')
  await until(`[...document.querySelectorAll('.tree .row .name')].some(n => n.textContent === 'Other first')`)
  await rowMenu('Other first'); await click(await menuItem('Move to…')); await click(await menuItem('Alpha'))
  check('moving never overwrites', (await until(`document.querySelector('.error')?.textContent.includes('already exists')`)) && (await disk('Beta/first.md')) === '# Other first\n')
  await click(await button('Dismiss'))

  // Folders: rename with F2, drag, delete.
  await click(await rowAt('Alpha')); await click(await rowAt('Alpha')) // selected and still open
  await key('F2'); await until(`document.activeElement?.matches('.tree input')`)
  await type('Gam[ma]'); await key('Enter')
  check('F2 renames a folder, without characters that break links', (await there('Gam ma/second.md')) && (await gone('Alpha/second.md')))
  check('the open note and its tab follow the folder', await is('Gam ma/second.md'), await crumb())
  await click(await at('.nav .back'))
  check('back and forward follow too', !(await crumb()).startsWith('Alpha/'), await crumb())
  from = await rowAt('Gam ma'); to = await rowAt('Beta')
  await lift(from, to); await drop(to)
  check('dragging a folder onto a folder moves it', await there('Beta/Gam ma/second.md'))
  from = await rowAt('Beta'); to = await rowAt('Gam ma')
  await lift(from, to)
  check('a folder cannot go into itself', await js(`return !document.querySelector('.row.drop')`))
  await drop(to)
  await rowMenu('Beta'); await shot('folder-menu-light'); await theme('dark'); await shot('folder-menu-dark'); await theme('light')
  await key('Escape')

  // Duplicate.
  await rowMenu('Third'); await click(await menuItem('Duplicate'))
  check('Duplicate copies and opens', (await is('Beta/third copy.md')) && (await disk('Beta/third copy.md')).replaceAll('Third copy', 'Third') === (await disk('Beta/third.md')) && (await names()).includes('Third copy'), await disk('Beta/third copy.md'))
  await click(await rowAt('Pages')); await click(await rowAt('Pages'))
  await openItem('Collections architecture'); await rowMenu('Collections architecture'); await click(await menuItem('Duplicate'))
  check('a page can be duplicated', await until(`window.__mock.read('pages/architecture copy.html')?.includes('<title>Collections architecture copy</title><h1>Architecture</h1>')`))

  await openItem('Other first'); await is('Beta/first.md')
  await rowMenu('Beta'); await click(await menuItem('Move to recycle bin'))
  check('deleting a folder deletes what was in it', (await gone('Beta/first.md')) && (await gone('Beta/Gam ma/second.md')))
  check('and closes its tabs and pins', await until(`!document.querySelector('.tree').textContent.includes('Pinned') && ![...document.querySelectorAll('[role="tab"]')].some(t => /first|second|third/i.test(t.textContent)) && !document.querySelector('.crumb')?.dataset.path?.startsWith('Beta/')`))
  // Nothing typed, nothing renamed: a title may hold characters a file name can't.
  await agentWrites('notes/what-is.md', '# What is C#?\n\nBody.\n'); await until(`document.querySelector('.tree').textContent.includes('What is C#?')`)
  await openItem('What is C#?'); await is('notes/what-is.md'); await key('F2'); await until(`document.activeElement?.matches('.tree input')`); await key('Enter')
  await new Promise((r) => setTimeout(r, 600))
  check('F2 and Enter without typing changes nothing', (await disk('notes/what-is.md')) === '# What is C#?\n\nBody.\n' && (await crumb()) === 'notes/what-is.md', await crumb())
  await theme('light'); await shot('after-light'); await theme('dark'); await shot('after-dark')
}
