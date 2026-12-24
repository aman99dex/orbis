// The Connect an agent dialog: setup text, the skill file, and whether an agent has been here.
export default async ({ check, js, until, size, click, key, type, shot, button }) => {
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
}
