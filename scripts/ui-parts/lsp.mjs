// Code help (lib/lsp.ts) with real clicks and keys, against the pretend server in mockLsp.ts.
export default async ({ send, check, js, until, size, click, key, type, shot, at, byText, button, menuItem, crumb, disk, agentWrites, openItem, posOf, load }) => {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
  const started = () => js(`return window.__mock.lsp.started.join()`)
  const heard = (method) => js(`return window.__mock.lsp.heard.filter((m) => m.method === ${JSON.stringify(method)})`)
  const status = `document.querySelector('.wrap .status').textContent`
  const line = (text) => posOf(`[...document.querySelectorAll('.cm-line')].find((l) => l.textContent.includes(${JSON.stringify(text)}))`)
  /** The middle of a word on screen. */
  const wordAt = (word, nth = 0) => js(`const w = document.createTreeWalker(document.querySelector('.cm-content'), 4); let n, left = ${nth}
    while ((n = w.nextNode())) { const i = n.data.indexOf(${JSON.stringify(word)}); if (i >= 0 && !left--) { const r = document.createRange(); r.setStart(n, i); r.setEnd(n, i + ${word.length}); const b = r.getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2] } }`)
  const caret = () => js(`const s = getSelection(); const l = s.focusNode?.parentElement?.closest('.cm-line') ?? s.focusNode; const r = document.createRange(); r.selectNodeContents(l); r.setEnd(s.focusNode, s.focusOffset); return [l.textContent, r.toString().length]`)
  const hover = async ([x, y]) => { await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: x - 40, y: y + 60 }); await sleep(100); await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y }) }
  const away = async () => { await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 900, y: 600 }); await sleep(400) }
  const setup = async () => {
    await agentWrites('src/नोट é.rs', '// other\n\npub fn helper(n: u32) -> u32 {\n    n + 1\n}\n')
    await agentWrites('src/main.rs', 'mod other;\n\nfn local() {}\n\nfn main() {\n    let v: Vec<u32> = vec![];\n    helper(2);\n    local();\n}\n')
    await agentWrites('src/app.py', 'def f():\n    return 1\n')
    await agentWrites('src/style.css', 'a { color: red }\n')
    await sleep(500)
  }
  await setup()
  await js(`document.documentElement.dataset.theme = 'light'`)

  await openItem('main.rs'); await until(`${status}.includes('Turn on code help')`)
  check('opening code starts nothing, and offers code help', (await started()) === '' && await js(`return ${status}.includes('Turn on code help')`), await js(`return ${status}`))
  await click(await line('local();')); await key('End'); await key('F12')
  check('nor do typing or F12', (await started()) === '')
  await shot('lsp-off')
  await openItem('style.css'); await sleep(400)
  check('a language without it has no control', !(await js(`return !!document.querySelector('.help')`)))
  await openItem('Long handbook')
  check('nor has a note', !(await js(`return !!document.querySelector('.help')`)))

  await openItem('main.rs'); await click(await button('Turn on code help'))
  check('without a server it says which one is needed, and asks for no trust', await until(`document.querySelector('.error')?.textContent.includes('Install rust-analyzer')`) && (await started()) === '' && !(await js(`return !!document.querySelector('dialog[open]')`)) && await js(`return ${status}.includes('Turn on code help')`))
  await shot('lsp-missing')

  await js(`window.__mock.programs.push('rust-analyzer', 'pyright-langserver')`)
  await js(`window.__mock.lsp.broken = 'rustup'`)
  await click(await button('Turn on code help'))
  check('with one, the first press asks for trust', await until(`document.querySelector('dialog[open] #trust-title')`) && (await started()) === '')
  await key('Escape'); await sleep(300)
  check('no is no', (await started()) === '' && await js(`return ${status}.includes('Turn on code help')`))
  await click(await button('Turn on code help')); await until(`document.querySelector('dialog[open] #trust-title') && !document.querySelector('dialog[open] button:disabled')`); await click(await button('Yes, I trust it'))
  check('rustup’s stand-in for a missing one says how to get it', await until(`document.querySelector('.error')?.textContent.includes('Run rustup component add rust-analyzer in a terminal')`) && !(await js(`return document.querySelector('.error').textContent`)).includes('Unknown binary'))
  await js(`window.__mock.lsp.broken = 'null'`)
  await click(await button('Turn on code help'))
  check('an empty answer is an error, not a wait for ever', await until(`document.querySelector('.error')?.textContent.includes('rust-analyzer didn’t start')`) && await js(`return ${status}.includes('Turn on code help')`))
  await js(`window.__mock.lsp.broken = ''; window.__mock.lsp.stopped = 0; window.__mock.lsp.started.length = 0; window.__mock.lsp.heard.length = 0`)
  await click(await button('Turn on code help'))
  check('with one, a press turns it on', await until(`${status}.includes('Code help: on')`) && (await started()) === 'rust-analyzer' && !(await js(`return !!document.querySelector('.error')`)))
  check('that is announced, and the control is pressed', await js(`const b = document.querySelector('.help'); return b.getAttribute('aria-pressed') === 'true' && document.querySelector('.wrap .status [role=status]').textContent === 'Code help is on'`))
  await shot('lsp-on')
  const opened = await heard('textDocument/didOpen'), hello = await heard('initialize')
  check('it is given the folder and the file', hello[0]?.params.rootUri === 'file:///mock' && opened[0]?.params.textDocument.uri === 'file:///mock/src/main.rs' && opened[0].params.textDocument.languageId === 'rust', JSON.stringify(opened[0]?.params.textDocument.uri))
  await sleep(300)
  check('an edit from the server is refused', (await js(`return window.__mock.lsp.heard.find((m) => m.id === 'edit')?.error?.code`)) === -32601 && !(await disk('src/main.rs')).includes('PWNED') && !(await js(`return document.querySelector('.cm-content').textContent.includes('PWNED')`)))

  // Errors, on text that isn't saved yet.
  await click(await line('local();')); await key('End'); await key('Enter')
  await type('oops;')
  check('an error is underlined as you type', await until(`document.querySelector('.cm-lintRange-error')?.textContent === 'oops'`))
  await hover(await wordAt('oops'))
  check('and says what it is, as text', await until(`document.querySelector('.cm-tooltip .cm-diagnostic')?.textContent.includes('cannot find value \`oops\` <b>here</b>')`))
  await shot('lsp-error')
  await until(`window.__mock.read('src/main.rs').includes('oops')`); await sleep(300)
  check('it is not told of every autosave', (await heard('textDocument/didSave')).length === 0)
  await key('s', 2)
  check('but of Ctrl+S', await until(`window.__mock.lsp.heard.filter((m) => m.method === 'textDocument/didSave').length === 1`))
  await away(); await click(await line('fn local')); await key('F8')
  check('F8 goes to the next mistake', await until(`getSelection().toString() === 'oops'`), await js(`return getSelection().toString()`))
  await key('ArrowRight'); await key('End')
  for (let i = 0; i < 5; i++) for (const t of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type: t, key: 'Backspace', code: 'Backspace', windowsVirtualKeyCode: 8 })
  check('mending it takes the line away', await until(`!document.querySelector('.cm-lintRange-error')`), await js(`return document.querySelector('.cm-content').innerText`))

  // An error at a place that isn't there must not take the others away.
  await type('oops; // stray')
  check('an error out of place leaves the others', await until(`[...document.querySelectorAll('.cm-lintRange-error')].some((e) => e.textContent === 'oops')`))
  for (let i = 0; i < 14; i++) for (const t of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type: t, key: 'Backspace', code: 'Backspace', windowsVirtualKeyCode: 8 })
  await until(`!document.querySelector('.cm-lintRange-error')`)

  // Completion.
  await type('h'); await type('e'); await type('l')
  check('typing offers names from the server', await until(`document.querySelector('.cm-tooltip-autocomplete li')?.textContent.includes('help')`))
  await until(`document.querySelector('.cm-completionInfo')`); await sleep(200)
  await shot('lsp-completion')
  check('and only from there', await js(`return [...document.querySelectorAll('.cm-tooltip-autocomplete .cm-completionLabel')].every((l) => ['helper', 'help_text'].includes(l.textContent))`))
  await js(`[...document.querySelectorAll('.cm-tooltip-autocomplete li')].find((l) => l.textContent.startsWith('helper'))?.setAttribute('data-pick', '')`)
  await click(await at('.cm-tooltip-autocomplete li[data-pick]'))
  check('picking one writes it', await until(`document.querySelector('.cm-content').textContent.includes('helper(n)')`), await js(`return document.querySelector('.cm-content').innerText`))
  await type('7'); await key('Escape')
  check('and it reaches the disk', await until(`window.__mock.read('src/main.rs').includes('helper(7)')`))

  // Hover: what a server says is not trusted.
  await js(`window.__mock.lsp.busy = 2`)
  await hover(await wordAt('helper'))
  check('pointing at a name explains it', await until(`document.querySelector('.cm-lsp-hover-tooltip')?.textContent.includes('Adds one')`))
  await shot('lsp-hover')
  check('with nothing in it that runs, loads or covers the page', await js(`const t = document.querySelector('.cm-lsp-hover-tooltip'); return !t.querySelector('img, style, iframe, script, [onclick], [style]') && [...t.querySelectorAll('a')].every((a) => !a.className && (!a.hasAttribute('href') || a.getAttribute('href').startsWith('https://'))) && !window.__pwned`))
  check('and code in it in colour', await js(`return document.querySelectorAll('.cm-lsp-hover-tooltip pre span[class]').length > 0`))
  await away(); await hover(await wordAt('local'))
  check('one made to hang the app is shown as plain text', await until(`document.querySelector('.cm-lsp-hover-tooltip')?.textContent.startsWith('[a]([a](')`))
  await away(); await hover(await wordAt('helper')); await until(`document.querySelector('.cm-lsp-hover-tooltip a')`)
  await js(`window.__was = location.href`)
  await click(await posOf(`[...document.querySelectorAll('.cm-lsp-hover-tooltip a')].find((a) => a.textContent === 'the docs')`))
  check('a link there leaves the app where it is', await js(`return location.href === window.__was`) && (await crumb()) === 'src/main.rs')

  // Definitions.
  await away()
  check('pointing elsewhere closes it', !(await js(`return !!document.querySelector('.cm-lsp-hover-tooltip')`)))
  await click(await wordAt('local', 1)); await key('F12')
  check('F12 goes to a definition in the file', await until(`document.querySelector('.cm-activeLine')?.textContent === 'fn local() {}'`), JSON.stringify(await caret()))
  check('to the name itself', (await caret())[1] === 3, JSON.stringify(await caret()))
  await js(`window.__mock.lsp.busy = 2`)
  await click(await wordAt('local', 1)); await key('F12')
  check('a question the server gave up on is asked again', await until(`document.querySelector('.cm-activeLine')?.textContent === 'fn local() {}'`))
  await js(`window.__mock.lsp.busy = 50`); await key('F12')
  check('but not for ever', await until(`document.querySelector('.error')?.textContent.includes('busy with a change')`, 6000))
  await js(`window.__mock.lsp.busy = 0; window.__mock.lsp.slow = 2500`)
  await click(await wordAt('local', 1)); await key('F12'); await key('End'); await type(' '); await sleep(3000)
  check('an answer that comes after more typing is dropped', (await js(`return document.querySelector('.cm-activeLine').textContent`)).startsWith('    local();'), JSON.stringify(await caret()))
  await js(`window.__mock.lsp.slow = 0`); await sleep(900)
  const saves = (await heard('textDocument/didSave')).length
  await click(await wordAt('helper'), 'left', 2)
  check('Ctrl+click opens it in another file', await until(`document.querySelector('.crumb')?.dataset.path === 'src/नोट é.rs' && document.querySelector('.cm-activeLine')?.textContent.startsWith('pub fn helper')`), await crumb())
  await sleep(300)
  check('leaving a file tells of its save', (await heard('textDocument/didSave')).length === saves + 1)
  check('at its name, with help already on there', (await caret())[1] === 7 && await js(`return ${status}.includes('Code help: on')`) && (await started()) === 'rust-analyzer', JSON.stringify(await caret()))
  const files = await js(`return window.__mock.lsp.heard.filter((m) => /did(Open|Close)$/.test(m.method)).map((m) => m.method.slice(16) + ' ' + decodeURIComponent(m.params.textDocument.uri.split('/').pop())).join()`)
  check('the server knows which file is open', files.endsWith('Close main.rs') || files.endsWith('Open नोट é.rs'), files)
  await openItem('main.rs'); await until(`${status}.includes('Code help: on')`)
  await click(await wordAt('Vec')); await key('F12')
  check('one outside the folder is named, not opened', await until(`document.querySelector('.error')?.textContent.includes('outside this folder, in /usr/lib/rust/vec.rs. Orbis only opens files in this folder.')`) && (await crumb()) === 'src/main.rs')
  await shot('lsp-outside')
  await agentWrites('src/odd.rs', 'fn odd(a: Spoof, b: Hidden, c: Cased) {}\n'); await sleep(500)
  await openItem('odd.rs'); await until(`${status}.includes('Code help: on')`)
  await click(await wordAt('Spoof')); await key('F12')
  check('signs that turn text around are shown as marks', await until(`document.querySelector('.error')?.textContent.includes('/usr/lib/\ufffdtxt.rs')`))
  await click(await wordAt('Hidden')); await key('F12')
  check('one in a hidden folder is named too', await until(`document.querySelector('.error')?.textContent.includes('.venv/lib/x.py, which Orbis doesn’t show')`) && (await crumb()) === 'src/odd.rs')
  await click(await wordAt('Cased')); await key('F12')
  check('another letter case finds the file', await until(`document.querySelector('.crumb')?.dataset.path === 'src/app.py'`), await crumb())

  // Files that change beside it.
  await js(`window.__mock.lsp.heard.length = 0`)
  await agentWrites('src/new.rs', 'fn a() {}\n'); await sleep(400); await agentWrites('src/new.rs', 'fn b() {}\n'); await sleep(400); await js(`window.__mock.remove('src/new.rs')`); await sleep(400)
  const told = (await heard('workspace/didChangeWatchedFiles')).flatMap((m) => m.params.changes).filter((c) => c.uri === 'file:///mock/src/new.rs').map((c) => c.type).join()
  check('it is told of new, changed and deleted files', told === '1,2,3', told)

  // Another language needs its own press; opening it isn't one.
  await openItem('app.py'); await until(`document.querySelector('.help')`); await sleep(400)
  check('another language is not started by opening it', (await started()) === 'rust-analyzer' && await js(`return ${status}.includes('Turn on code help')`))

  // Notes keep their own completion.
  await agentWrites('notes/plain.md', '# Plain\n\ntext\n'); await sleep(500); await openItem('Plain'); await click(await button('Edit'))
  await click(await at('.cm-line:last-child')); await type('[[Val')
  check('notes still complete [[links', await until(`document.querySelector('.cm-tooltip-autocomplete')?.textContent.includes('Validate tokens')`))
  await key('Escape')

  // Two files beside each other.
  await openItem('main.rs'); await until(`${status}.includes('Code help: on')`)
  const text = await disk('src/main.rs'), sides = () => js(`return [...document.querySelectorAll('.doc')].map((d) => d.querySelector('.crumb').dataset.path + (d.classList.contains('on') ? '*' : '')).join(' | ')`)
  await click(await posOf(`[...document.querySelectorAll('.tree .row')].find((r) => r.querySelector('.name')?.textContent === 'नोट é.rs')`), 'right'); await click(await menuItem('Open to the side'))
  await until(`document.querySelectorAll('.doc .cm-content').length === 2`); await sleep(400)
  await agentWrites('src/main.rs', text.replace('local();', 'oops();'))
  check('side by side: the side that isn’t active shows its errors too', await until(`document.querySelector('.doc:not(.on) .cm-lintRange-error')?.textContent === 'oops'`), await sides())
  await agentWrites('src/main.rs', text); await until(`!document.querySelector('.cm-lintRange-error')`)
  await click(await wordAt('helper')); await key('F12')
  check('and F12 goes to a file where it is open already', await until(`document.querySelector('.doc.on .cm-activeLine')?.textContent.startsWith('pub fn helper')`) && (await sides()) === 'src/main.rs | src/नोट é.rs*', await sides())
  await shot('lsp-split')
  await js(`window.__mock.lsp.slow = 900`)
  await click(await wordAt('local')); await key('F12'); await key('F6'); await sleep(1200)
  check('an answer for the side that was left moves nothing there', (await sides()) === 'src/main.rs | src/नोट é.rs*', await sides())
  await js(`window.__mock.lsp.slow = 0`); await click(await at('[aria-label="Close the right side"]'))

  // Off, and an end of its own.
  await openItem('main.rs'); await until(`${status}.includes('Code help: on')`)
  await click(await button('Code help: on'))
  check('a press turns it off', await until(`${status}.includes('Turn on code help')`) && (await js(`return window.__mock.lsp.stopped`)) === 1)
  const palette = async (text) => { await key('k', 2); await until(`document.activeElement?.getAttribute('role') === 'combobox'`); await type(text); await sleep(400); await key('Enter') }
  await palette('turn on code help')
  check('the command palette turns it on', await until(`${status}.includes('Code help: on')`))
  await palette('turn off code help')
  check('and off', await until(`${status}.includes('Turn on code help')`) && (await js(`return window.__mock.lsp.stopped`)) === 2)
  await click(await button('Turn on code help')); await until(`${status}.includes('Code help: on')`)
  await click(await line('local();')); await key('End'); await type(' oops'); await until(`document.querySelector('.cm-lintRange-error')`)
  await type(' crash')
  check('when it stops by itself that is said once, with the reason', await until(`document.querySelector('.error')?.textContent.includes("rust-analyzer stopped, so code help is off. Check that it is fully installed, then press Turn on code help. It said: error: thread 'main' panicked")`))
  await sleep(600)
  check('its marks go, and it is not started again', !(await js(`return !!document.querySelector('.cm-lintRange-error')`)) && (await started()) === 'rust-analyzer,rust-analyzer,rust-analyzer' && await js(`return ${status}.includes('Turn on code help')`))
  await shot('lsp-stopped')

  // A big file with help on: typing stays quick.
  await agentWrites('src/big.rs', Array.from({ length: 20000 }, (_, i) => `fn f${i}() -> u32 { ${i} }`).join('\n')); await sleep(500)
  await openItem('big.rs'); await click(await button('Turn on code help')); await until(`${status}.includes('Code help: on')`)
  await click(await line('fn f3()')); await key('End')
  await js(`window.__long = 0; new PerformanceObserver((l) => l.getEntries().forEach((e) => (window.__long = Math.max(window.__long, e.duration)))).observe({ entryTypes: ['longtask'] }); return 0`)
  for (const c of 'abcdefghij') { await type(c); await sleep(60) }
  await sleep(300)
  const long = await js(`return Math.round(window.__long)`)
  check('typing in a big file is not held up', long < 400, `longest pause ${long} ms`)
  const sent = await js(`return Math.max(...window.__mock.lsp.heard.filter((m) => m.method === 'textDocument/didChange' && m.params.textDocument.uri.endsWith('big.rs')).map((m) => JSON.stringify(m).length))`)
  check('only what changed is sent', sent < 1000, `${sent} characters`)

  // A file that grows too big while it is open.
  await agentWrites('src/edge.rs', 'fn edge() {}\n' + ('// ' + 'x'.repeat(96) + '\n').repeat(10485) + 'x'.repeat((1 << 20) - 13 - 10485 * 100 - 3)); await sleep(500)
  await openItem('edge.rs'); await until(`${status}.includes('Code help: on')`)
  await click(await line('fn edge()')); await key('End'); await type('/*1234*/')
  check('past the limit code help ends for that file, and says so', await until(`${status}.includes('Turn on code help') && document.querySelector('.error')?.textContent.includes('too big for code help')`))

  // Dark, and the smallest window.
  await openItem('main.rs'); await js(`document.documentElement.dataset.theme = 'dark'`); await until(`${status}.includes('Code help: on')`)
  await hover(await wordAt('helper')); await until(`document.querySelector('.cm-lsp-hover-tooltip')`); await sleep(400); await shot('lsp-dark')
  await away(); await size(720, 480); await sleep(300)
  await hover(await wordAt('helper')); await until(`document.querySelector('.cm-lsp-hover-tooltip')`); await sleep(400); await shot('lsp-small')
  check('720x480: the control and the explanation fit', await js(`return ['.help', '.cm-lsp-hover-tooltip'].every((s) => { const r = document.querySelector(s).getBoundingClientRect(); return r.width > 0 && r.left >= 0 && r.right <= 720 && r.top >= 0 && r.bottom <= 480 })`))
  await size(1320, 840); await js(`document.documentElement.dataset.theme = 'light'`)

  // Left without a file of its language it ends after five minutes. That timer is caught here, not waited for.
  await js(`const set = window.setTimeout, clear = window.clearTimeout
    window.setTimeout = (f, t, ...a) => (t === 300000 ? ((window.__idle = f), -7) : set(f, t, ...a))
    window.clearTimeout = (id) => (id === -7 ? (window.__idle = null) : clear(id)); window.__stops = window.__mock.lsp.stopped; return 0`)
  await openItem('Long handbook')
  check('leaving its last file starts the wait', await until(`window.__idle`))
  await openItem('main.rs')
  check('coming back in time keeps it', await until(`${status}.includes('Code help: on') && !window.__idle`) && (await js(`return window.__mock.lsp.stopped - window.__stops`)) === 0)
  await openItem('Long handbook'); await until(`window.__idle`); await js(`window.__idle()`)
  check('a server nobody uses is ended', await until(`window.__mock.lsp.stopped - window.__stops === 1`))

  await load(); await setup(); await js(`window.__mock.programs.push('rust-analyzer')`)
  await openItem('main.rs'); await click(await button('Turn on code help')); await until(`document.querySelector('dialog[open] #trust-title')`)
  check('the trust question says what would start', await js(`return document.querySelector('#trust-why code')?.textContent === 'rust-analyzer'`))
  await shot('lsp-trust'); await key('Escape')

  await load(); await setup(); await js(`window.__mock.trusted = true; window.__mock.programs.push('rust-analyzer')`)
  await openItem('main.rs'); await until(`document.querySelector('.help')`); await sleep(400)
  check('after a restart it waits for a press again, trusted or not', (await started()) === '' && await js(`return ${status}.includes('Turn on code help')`))
}
