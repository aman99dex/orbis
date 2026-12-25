// Typed text when saving fails: it is tried again, and never thrown away without a warning.
export default async ({ check, js, until, click, key, type, at, openItem, edit, disk, agentWrites }) => {
  const file = 'notes/losing.md'
  const close = () => js(`dispatchEvent(new Event('beforeunload', { cancelable: true })); await new Promise((r) => setTimeout(r, 700)); return document.querySelector('.error')?.innerText ?? ''`)
  const failing = (on) => js(`window.__mock.failSave = ${on ? `"Can't save losing.md: it is read-only"` : `''`}`)
  await agentWrites(file, '---\nstatus: todo\n---\n# Losing\n\ntext')
  await edit('Losing')

  await failing(true); await type(' ONE')
  check('a failed save says so', await until(`document.querySelector('.error')?.innerText.includes("Can't save")`))
  await failing(false)
  check('and is tried again without another key', await until(`window.__mock.read('${file}').includes('ONE')`, 9000))
  check('the message goes once it worked', await until(`!document.querySelector('.error')`))

  await failing(true); await type(' TWO')
  check('closing with text that can’t be saved warns', (await close()).includes('Close again'))
  await failing(false); await type(' THREE'); await until(`window.__mock.read('${file}').includes('THREE')`, 9000)
  await failing(true); await type(' FOUR')
  check('and warns again after a save that worked in between', (await close()).includes('Close again'), await js(`return document.querySelector('.error')?.innerText`))
  await failing(false); await until(`window.__mock.read('${file}').includes('FOUR')`, 9000)

  await openItem('Long handbook'); await openItem('Losing')
  await click(await at('input[aria-label="status"]')); await key('End'); await type('-HALF'); await key('Tab', 2)
  check('a property still being typed is saved when a key leaves the file', await until(`window.__mock.read('${file}').includes('todo-HALF')`), await disk(file))

  // A field shows some values otherwise than they are written: only looking at one changes nothing.
  const lines = '---\nwhen: 2024-02-30\n---\n# Looking\n\ntext'
  await agentWrites('notes/looking.md', lines); await openItem('Looking')
  await click(await at('input[aria-label="when"]')); await key('Tab', 2); await openItem('Losing'); await openItem('Looking')
  check('a property that was only clicked stays as it was', await js(`return window.__mock.read('notes/looking.md') === ${JSON.stringify(lines)}`), await disk('notes/looking.md'))

  // The info panel's own warning, asked for again after a save that worked.
  const panel = (on) => js(`window.__mock.failCard = ${on ? `'broken card'` : `''`}`)
  const title = async (t) => { await click(await at('aside[aria-label="Card"] textarea')); await key('End'); await type(t) }
  await openItem('Losing'); await panel(true); await title(' A')
  check('closing warns about the info panel', /again/.test(await close()))
  await panel(false); await js(`document.querySelector('aside[aria-label="Card"] form').requestSubmit()`); await until(`!!window.__mock.read('${file}').match(/ A/)`)
  await panel(true); await title(' B'); await key('Shift')
  check('and again after it was saved in between', /again/.test(await close()), await js(`return document.querySelector('.error')?.innerText`))
  await panel(false)
}
