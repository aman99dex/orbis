// The Connect an agent dialog: setup text, the skill file, and whether an agent has been here.
// And the New agent menu: which agents are installed, and what starting one runs.
export default async ({ check, js, until, size, click, key, type, shot, button, at, load }) => {
  await js(`window.__mock.agent('notes/agent-was-here.md', '# Agent was here\\n')`)
  await js(`window.__copied = []; navigator.clipboard.writeText = async (t) => { window.__copied.push(t) }`)
  await key('k', 2); await type('Connect an agent'); await key('Enter')
  check('the connect dialog opens', await until(`document.querySelector('dialog.connect[open]')`))
  check('it says when an agent last changed something', await until(`/Last agent change: Claude Code, just now/.test(document.querySelector('dialog.connect .seen').textContent)`), await js(`return document.querySelector('dialog.connect .seen').textContent`))
  await click(await button('Copy skill file'))
  check('the skill file is copied', await until(`window.__copied.at(-1)?.startsWith('---') && window.__copied.at(-1).includes('name: orbis')`))
  check('and the button says so', await until(`document.querySelector('dialog.connect .other').textContent === 'Copied'`))
  await click(await button('Copy'))
  check('the setup text still copies', await until(`window.__copied.at(-1)?.startsWith('claude mcp add orbis')`))
  await shot('agents-connect')
  await size(720, 480)
  check('720x480: the dialog fits', await js(`const r = document.querySelector('dialog.connect').getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && r.bottom <= innerHeight && document.documentElement.scrollWidth <= 720`))
  await shot('agents-connect-small')
  await key('Escape')

  await size(1320, 840)
  await load()
  const items = () => js(`return [...document.querySelectorAll('[role=menu][aria-label="New agent"] [role=menuitem]')].map((b) => b.textContent.replace(/\\s+/g, ' ').trim())`)
  const ran = () => js(`return window.__mock.ran`)
  const installed = (...names) => js(`window.__mock.programs = ${JSON.stringify(names)}`)
  const opened = `document.querySelector('.terminal [aria-label="New agent"]')`
  const palette = async (q) => { await key('k', 2); await type(q); await until(`document.querySelector('dialog[open]')`) }
  const offered = () => js(`return [...document.querySelectorAll('dialog[open] [role=option]')].map((o) => o.textContent.trim())`)

  // From the palette, before any terminal has been opened.
  await installed('claude', 'codex')
  await palette('New agent')
  check('the palette offers the installed agents, and no other', await until(`document.querySelector('dialog[open]')?.textContent.includes('New agent: Codex')`) &&
    !(await js(`return document.querySelector('dialog[open]').textContent.includes('Gemini')`)), JSON.stringify(await offered()))
  await key('Enter')
  check('the first start in a folder asks for trust', await until(`document.querySelector('dialog[open] #trust-title')`) && (await ran()).length === 0)
  await until(`!document.querySelector('dialog[open] button:disabled')`); await click(await button('Yes, I trust it'))
  check('then Claude Code starts, given the servers file and nothing else', await until(`window.__mock.ran.length === 1`, 15000) &&
    JSON.stringify(await ran()) === JSON.stringify([{ words: ['claude', '--mcp-config', 'C:\\Users\\you\\AppData\\Roaming\\dev.orbis.desktop\\agents\\claude-1.json'], env: {} }]), JSON.stringify(await ran()))
  const beside = () => js(`return document.querySelector('.terminal .ran span')?.textContent`)
  check('saying beside the command that it is linked', (await beside()) === 'Linked to Orbis. Try asking: what is in my notes?', await beside())
  check('in a terminal tab with its name', await js(`return [...document.querySelectorAll('.terminal [role=tab]')].some((t) => t.textContent.startsWith('Claude Code'))`))

  await until(`[...document.querySelectorAll('.terminal [role=tab]')].some((t) => t.textContent === 'Claude Code (done)')`) // the longer name moves the button
  await click(await at('.terminal [aria-label="New agent"]'))
  check('the menu lists all three in order, saying which is missing', await until(`document.querySelectorAll('[role=menu][aria-label="New agent"] [role=menuitem]').length === 3`) &&
    JSON.stringify(await items()) === JSON.stringify(['Claude Code', 'Codex', 'Gemini CLI Not installed. Get it, then restart Orbis']), JSON.stringify(await items()))
  check('and says what a coding agent is', await js(`return document.getElementById(document.querySelector('[role=menu][aria-label="New agent"]').getAttribute('aria-describedby'))?.textContent.startsWith('Coding agents are AI programs')`))
  check('the keyboard is on the first', await js(`return document.activeElement?.textContent.trim() === 'Claude Code'`))
  const fits = () => js(`const r = document.querySelector('[role=menu][aria-label="New agent"]').getBoundingClientRect(); return r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight`)
  check('and it is all on screen', await fits())
  await shot('agents-menu')
  await key('ArrowDown'); await key('Enter')
  check('choosing Codex with the keys opens another tab with its words', await until(`window.__mock.ran.length === 2`, 15000) && (await ran())[1].words[0] === 'codex' && (await ran())[1].words.at(-1).startsWith('mcp_servers.orbis.args = ['), JSON.stringify((await ran())[1]))
  await click(await at('.terminal [aria-label="New agent"]')); await key('Enter')
  check('a second Claude Code gets its own tab', await until(`window.__mock.ran.length === 3`, 15000) && await js(`return [...document.querySelectorAll('.terminal [role=tab]')].filter((t) => t.textContent.startsWith('Claude Code')).length === 2`))
  await click(await at('.terminal [aria-label="New agent"]')); await key('Escape')
  check('Escape closes the menu', await until(`!document.querySelector('[role=menu][aria-label="New agent"]')`))

  await installed('gemini')
  await click(await at('.terminal [aria-label="New agent"]'))
  check('Gemini says it opens without Orbis', await until(`document.querySelector('[role=menu][aria-label="New agent"]')?.textContent.includes('its changes aren\\'t marked for undo')`), JSON.stringify(await items()))
  await click(await at('[role=menu][aria-label="New agent"] [role=menuitem]:last-child'))
  check('and starts as it is', await until(`window.__mock.ran.length === 4`, 15000) && JSON.stringify((await ran())[3]) === '{"words":["gemini"],"env":{}}', JSON.stringify((await ran())[3]))
  check('saying it is not linked', (await beside()) === 'Not linked to Orbis', await beside())

  await installed()
  await size(720, 480)
  await click(await at('.terminal [aria-label="New agent"]'))
  check('with none installed the menu says so', await until(`document.querySelector('[role=menu][aria-label="New agent"]')?.textContent.includes('No coding agent is installed')`))
  check('720x480: the menu fits', await fits(), await js(`return JSON.stringify(document.querySelector('[role=menu][aria-label="New agent"]')?.getBoundingClientRect()) + innerWidth + 'x' + innerHeight`))
  await shot('agents-menu-none-small')
  await click(await at('[role=menu][aria-label="New agent"] [role=menuitem]'))
  check('and a missing one starts nothing', (await ran()).length === 4 && !(await js(`return !!document.querySelector('[role=menu][aria-label="New agent"]')`)))
  check('but opens its official page', await until(`window.__mock.opened === 'https://code.claude.com/docs/en/setup'`), await js(`return window.__mock.opened`))
  check('and leaves the keyboard on the button', await js(`return document.activeElement?.getAttribute('aria-label') === 'New agent'`))
  await palette('New agent')
  check('the palette says how to get one', await until(`document.querySelector('dialog[open]')?.textContent.includes('none installed')`), JSON.stringify(await offered()))
  await key('Escape')

  await size(1320, 840)
  await js(`document.documentElement.dataset.theme = 'light'`)
  await installed('claude')
  await click(await at('.terminal [aria-label="New agent"]'))
  await until(`document.querySelector('[role=menu][aria-label="New agent"]')`)
  await shot('agents-menu-light')
  await key('Escape')
}
