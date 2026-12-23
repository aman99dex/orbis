// Properties, table and board views, backlinks, rename, daily notes and templates.
export default async ({ send, check, js, until, size, wheel, click, key, type, shot, at, posOf, button, menuItem, crumb, disk, load }) => {
  const pause = (ms = 500) => new Promise((r) => setTimeout(r, ms))
  const open = async (name) => { await key('k', 2); await type(name); await pause(300); await key('Enter'); await pause() }
  const field = (label) => at(`[aria-label="${label}"]`)
  await js(`const m = window.__mock
    m.write('work/alpha.md', '---\\nstatus: todo\\nrating: 3\\ndue: 2026-12-24\\n---\\n# Alpha\\n\\nbody\\n')
    m.write('work/beta.md', '---\\nstatus: doing\\nshipped: false\\n---\\n# Beta\\n\\nsee [[alpha]]\\n')
    m.write('work/gamma.md', '# Gamma\\n\\nAlpha is mentioned here.\\n')
    m.write('templates/meeting.md', '# {{title}}\\n\\nOn {{date}}\\n')
    for (let i = 0; i < 2000; i++) m.write('big/n' + i + '.md', '---\\nstatus: todo\\n---\\n# N ' + i + '\\n', true)
    m.write('big/last.md', '# Zz last\\n')`)
  await pause(1500)

  // Properties and backlinks in the info panel.
  await open('Alpha')
  check('the panel lists the note linking here with its line', await until(`[...document.querySelectorAll('aside h4')].some(h => h.textContent === 'Linked here') && document.querySelector('aside[aria-label="Card"]').textContent.includes('see [[alpha]]')`))
  check('and the unlinked mention', await until(`document.querySelector('aside[aria-label="Card"]').textContent.includes('Alpha is mentioned here')`))
  await click(await field('rating'))
  await js(`document.querySelector('[aria-label="rating"]').select()`)
  await type('5'); await key('Tab'); await pause()
  check('editing a property writes only its line', (await disk('work/alpha.md')) === '---\nstatus: todo\nrating: 5\ndue: 2026-12-24\n---\n# Alpha\n\nbody\n', JSON.stringify(await disk('work/alpha.md')))
  await click(await field('New property name')); await type('owner'); await pause(200); await click(await button('Add'))
  check('a property can be added', (await disk('work/alpha.md')).includes('\nowner: '), await disk('work/alpha.md'))
  await click(await field('Remove property owner')); await pause()
  check('and removed', !(await disk('work/alpha.md')).includes('owner'))
  await shot('properties')

  // A table of the folder, from the palette.
  await click(await posOf(`[...document.querySelectorAll('.tree .row')].find(r => r.querySelector('.name')?.textContent === 'work')`))
  await key('k', 2); await type('New table view'); await pause(300); await key('Enter'); await pause(800)
  check('the table view is a file in the folder', (await disk('work/Table.view.json'))?.includes('"table"'))
  check('it shows the folder’s notes', await until(`document.querySelectorAll('td .open').length === 3`), await js(`return document.querySelectorAll('td .open').length`))
  await click(await field('status of Alpha: todo'))
  await js(`document.querySelector('td input[type="text"]').select()`)
  await type('done'); await key('Enter'); await pause()
  check('a cell edits the note in place', (await disk('work/alpha.md')).includes('status: done\n'), await disk('work/alpha.md'))
  await click(await field('shipped of Beta')); await pause()
  check('a checkbox cell writes true', (await disk('work/beta.md')).includes('shipped: true'))
  await click(await button('status')); await pause()
  check('sorting is kept in the view file', (await disk('work/Table.view.json')).includes('"by": "status"'))
  await click(await field('New note title')); await type('Delta'); await key('Enter'); await pause(800)
  check('a new row creates a note', await until(`document.querySelectorAll('td .open').length === 4`))
  await click(await field('Filter')); await type('doing'); await pause()
  check('the filter narrows the rows', (await js(`return document.querySelectorAll('td .open').length`)) === 1)
  await shot('table')
  await js(`const i = document.querySelector('[aria-label="Filter"]'); i.select()`); await key('Delete'); await pause()

  // The board: drag with the mouse, move with the keyboard, add a card.
  await click(await button('Board')); await pause()
  const card = (t) => `[...document.querySelectorAll('.card')].find(c => c.querySelector('b').textContent === '${t}')`
  const lane = (n) => `document.querySelector('[data-lane="${n}"]')`
  await posOf(lane('done'))
  const from = await posOf(card('Beta')), to = await posOf(lane('done'))
  const mouse = (type, [x, y], buttons = 1) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons, clickCount: 1 })
  await mouse('mousePressed', from)
  for (let i = 1; i <= 8; i++) await mouse('mouseMoved', [from[0] + (to[0] - from[0]) * i / 8, from[1] + (to[1] + 60 - from[1]) * i / 8])
  await shot('board-drag')
  await mouse('mouseReleased', [to[0], to[1] + 60], 0); await pause(800)
  check('dragging a card writes the property', (await disk('work/beta.md')).includes('status: done'), await disk('work/beta.md'))
  await js(`${card('Beta')}.focus()`); await key('ArrowLeft', 8); await pause(800)
  check('Shift+Left moves a card back a column', (await disk('work/beta.md')).includes('status: doing'), await disk('work/beta.md'))
  check('focus stays on the moved card', (await js(`return document.activeElement?.querySelector('b')?.textContent`)) === 'Beta')
  await click(await field('Add a note to todo')); await type('Epsilon'); await key('Enter'); await pause(900)
  check('a card added in a column has its value', await until(`${lane('todo')}.textContent.includes('Epsilon')`))
  await shot('board')

  await click(await button('Calendar')); await pause()
  check('the calendar shows a note on its date', await until(`[...document.querySelectorAll('.days time')].some(t => t.getAttribute('datetime') === '2026-12-24' && t.parentElement.textContent.includes('Alpha'))`))
  await shot('calendar')

  // 2,000 notes: only what is in sight is in the page.
  await js(`window.__mock.write('big/Table.view.json', '{"view":"table"}')`); await pause(800)
  await open('Table.view.json big')
  await js(`const r = [...document.querySelectorAll('.tree .row')].find(r => r.title === 'big' || r.querySelector('.name')?.textContent === 'big'); r?.scrollIntoView()`)
  if (!(await js(`return document.querySelector('.crumb')?.dataset.path === 'big/Table.view.json'`))) {
    await js(`window.__mock.write('All.view.json', '{"view":"table","folder":"big","sort":{"by":"title"}}')`); await pause(800)
    await open('All.view')
  }
  await until(`document.querySelector('td .open')`, 15000)
  const rows = await js(`return document.querySelectorAll('tbody tr').length`)
  check('2,000 notes render only the visible rows', rows < 80 && (await js(`return document.querySelector('.count').textContent`)).includes('2001'), String(rows))
  const [x, y] = await at('.view .scroll')
  await wheel(x, y, 40000, 4)
  check('the table scrolls to its last row', await until(`[...document.querySelectorAll('td .open')].some(b => b.textContent === 'Zz last')`))

  // Daily note and template.
  await key('d', 2); await pause(900)
  const day = await js(`return new Date().toLocaleDateString('sv')`)
  check('Ctrl+D opens today’s note', (await crumb()) === `notes/daily/${day}.md`, await crumb())
  await key('k', 2); await type('New from template'); await pause(300); await key('Enter'); await pause(900)
  const made = await crumb()
  check('a template fills date and title', (await disk(made))?.includes(`On ${day}`) && (await disk(made)).startsWith(`# meeting ${day}`), made)

  await size(720, 480)
  await open('Table.view'); await shot('table-small')
  await size(1320, 840)
}
