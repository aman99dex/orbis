// What a new user trips over: lost card edits, renames, narrow windows, hidden commands.
export default async ({ check, js, until, size, click, key, type, shot, at, button, menuItem, disk, agentWrites, openItem, posOf, crumb }) => {
  const pause = (ms = 600) => new Promise((r) => setTimeout(r, ms))
  const value = (sel) => js(`return document.querySelector(${JSON.stringify(sel)})?.value ?? ''`)
  const palette = async (text) => { await key('k', 2); await type(text); await pause(350) }
  const options = () => js(`return [...document.querySelectorAll('#hits [role="option"] .t')].map(e => e.textContent)`)
  const end = async (sel) => { await click(await at(sel)); await js(`const e = document.querySelector(${JSON.stringify(sel)}); e.setSelectionRange(e.value.length, e.value.length)`) }
  const rowMenu = async (name) => { await openItem(name); await click(await at('.row.sel .more')) }
  const rename = async (name, to) => { await openItem(name); await key('F2'); await pause(200); await type(to); await key('Enter'); await pause(900) }
  const card = 'aside[aria-label="Card"]'

  // 1. Card edits are saved on the way out.
  await openItem('Validate tokens at the edge')
  await end('#card-summary'); await type(' SAVED-ON-LEAVE')
  await click(await at(`${card} input[aria-label="Add a tag"]`)); await type('typed-tag')
  await openItem('Long handbook'); await pause()
  const left = await disk('notes/auth-decision.md')
  check('opening another file saves the card form', left.includes('SAVED-ON-LEAVE') && left.includes('typed-tag'), left)

  await end(`${card} .title`); await type(' TYPED')
  await agentWrites('notes/long-handbook.md', (await disk('notes/long-handbook.md')) + '\nFrom outside.\n'); await pause()
  check('an outside change keeps what is typed in the form', (await value(`${card} .title`)) === 'Long handbook TYPED', await value(`${card} .title`))
  await js(`window.dispatchEvent(new Event('beforeunload', { cancelable: true }))`); await pause()
  const closed = await disk('notes/long-handbook.md')
  check('closing the window saves the card form', closed.includes('Long handbook TYPED') && closed.includes('From outside.'), closed.slice(0, 160))

  // 2 and 9. Renames.
  await agentWrites('Tasks.view.json', '{ "view": "table", "folder": "" }\n')
  await agentWrites('notes/old-name.md', '# Old name\n\nBody.\n'); await pause()
  await rename('Tasks', 'Work')
  check('renaming a view keeps .view.json', !!(await disk('Work.view.json')))
  await rename('Old name', 'New [name] #1')
  const moved = await disk('notes/New name 1.md').catch(() => '')
  check('a new note name loses # [ ] and the heading follows', moved === '# New name 1\n\nBody.\n', JSON.stringify(moved))
  await js(`window.__mock.left = ['notes/Third name.md']`)
  await rename('New name 1', 'Third name')
  const said = await js(`return document.querySelector('.error')?.innerText ?? ''`)
  check('a card that stayed behind after a rename is said', said.includes('notes/Third name.md') && said.includes('Rename it back'), said)
  await js(`window.__mock.left = undefined`)

  // 3. Mixed line endings survive an edit.
  await agentWrites('notes/mixed.md', '# Mixed\r\none\ntwo\r\n'); await pause()
  await openItem('Mixed'); await click(await button('Edit')); await click(await at('.cm-line:nth-child(2)')); await key('End'); await type('X'); await pause(1200)
  check('untouched lines keep their own ending', (await disk('notes/mixed.md')) === '# Mixed\r\noneX\ntwo\r\n', JSON.stringify(await disk('notes/mixed.md')))
  await click(await button('Read'))

  // 8. Files at the top level come before the folders.
  const order = await js(`const t = document.querySelector('.tree'); t.scrollTop = 0; await new Promise(r => setTimeout(r, 100)); return [...t.querySelectorAll('.row')].slice(0, 3).map(r => r.getAttribute('aria-expanded') === null)`)
  check('top-level files are listed before the folders', order[0] === true, String(order))

  // 7. Search words.
  await palette('board')
  const hits = await options()
  check('"board" offers the board view before the shortcuts', hits.includes('New board view') && !(hits.indexOf('Keyboard shortcuts') > -1 && hits.indexOf('Keyboard shortcuts') < hits.indexOf('New board view')), hits.join(' | '))
  await key('Escape')
  for (const [q, label] of [['daily journal', 'Open today’s note'], ['font zoom', 'Larger text'], ['export download', 'Export everything as a zip'], ['settings preferences', 'Theme: Dark'], ['import', 'Import a zip']]) {
    await palette(q)
    check(`"${q}" finds ${label}`, (await options()).includes(label), (await options()).join(' | '))
    await key('Escape')
  }

  // 6. New template, then the New menu.
  await palette('New template'); await key('Enter'); await pause(900)
  check('"New template" makes an example', (await disk('templates/Untitled template.md')).includes('{{title}}') && (await crumb()) === 'templates/Untitled template.md', await crumb())
  const newMenu = async () => { await click(await at('button.new')); return js(`return [...document.querySelectorAll('[role="menu"][aria-label="New"] [role="menuitem"]')].map(e => e.textContent.trim())`) }
  const items = await newMenu()
  check('the New menu has today, views and templates', ['Today’s note', 'Table', 'Board', 'Calendar', 'From template: Untitled template'].every((x) => items.includes(x)), items.join(' | '))
  await shot('new-menu')
  await click(await menuItem('From template: Untitled template')); await pause(900)
  check('a template fills in', /notes\/Untitled template \d{4}-\d\d-\d\d\.md/.test(await crumb()), await crumb())
  await newMenu(); await click(await menuItem('Today’s note')); await pause(900)
  check("New > Today's note opens it", (await crumb()).startsWith('notes/daily/'), await crumb())
  await newMenu(); await click(await menuItem('Calendar')); await pause(900)
  check('New > Calendar opens one and says how to fill it', await until(`document.querySelector('.view .none')?.textContent.includes('due')`), await crumb())
  await shot('calendar-empty')

  // 5 and 12. The file menu and settings.
  await rowMenu('Long handbook TYPED')
  const file = await js(`return [...document.querySelectorAll('.menu.float [role="menuitem"]')].map(e => e.textContent.trim())`)
  check('a note\'s menu offers the three exports', ['Export as PDF', 'Export slides as PDF', 'Export as HTML'].every((x) => file.includes(x)), file.join(' | '))
  await shot('file-menu')
  await key('Escape')
  await click(await at('.gear'))
  const scale = () => js(`return getComputedStyle(document.documentElement).getPropertyValue('--text-scale')`)
  await click(await menuItem('Larger'))
  check('settings changes the text size', (await scale()).trim() === '1.1', await scale())
  await click(await at('.gear')); await shot('settings'); await click(await menuItem('Normal'))

  // 4 and 14. Narrow windows.
  await openItem('Long handbook TYPED')
  await size(720, 480); await pause()
  const shown = () => js(`const a = document.querySelector('${card}'); return !!a && a.getBoundingClientRect().width > 0 && a.getBoundingClientRect().right <= innerWidth`)
  check('narrow: the panel starts closed, its button stays', !(await shown()) && (await js(`return document.querySelector('button.panel').getBoundingClientRect().width > 0`)))
  check('narrow: the search button says "Search"', (await js(`return document.querySelector('.find').innerText`)).split('\n')[0].trim() === 'Search')
  await click(await at('button.panel'))
  check('narrow: the button opens the panel over the note', await shown())
  await shot('narrow-panel')
  await end(`${card} .title`); await type(' AGAIN'); await key('Escape'); await pause(900)
  check('narrow: Esc closes it and saves', !(await shown()) && (await disk('notes/long-handbook.md')).includes('TYPED AGAIN'))
  await click(await at('button.panel')); await click(await at('button.panel'))
  check('narrow: the button closes it too', !(await shown()))
  await js(`document.documentElement.dataset.theme = 'dark'`); await click(await at('button.panel')); await shot('narrow-dark')
  await size(1320, 840); await shot('wide-dark')

  // 10 and 11. Slides: a diagram takes the width, and empty notes say how to add some.
  await js(`document.documentElement.dataset.theme = 'light'`)
  await agentWrites('notes/flow.md', '# Flow\n\n```mermaid\nflowchart LR\n  A[Write] --> B[Link] --> C[Present]\n```\n'); await pause()
  await openItem('Flow'); await shot('wide-light')
  for (const [w, h] of [[1320, 840], [720, 480]]) {
    await size(w, h); await click(await button('Present')); await until(`document.querySelector('.deck .diagram svg')`, 20000); await pause()
    const box = await js(`const r = document.querySelector('.deck .diagram svg').getBoundingClientRect(); return [r.width, r.height, innerWidth, innerHeight]`)
    check(`${w}x${h}: a diagram uses the slide's width`, box[0] > box[2] * 0.6 && box[1] <= box[3] * 0.66, box.map(Math.round).join())
    await key('s'); await pause(); await shot(`slide-${w}`)
    if (w === 1320) check('empty notes say how to add them', await js(`return document.querySelector('.deck .notes')?.innerText.includes('Note:')`))
    await key('Escape'); await key('Escape'); await pause()
  }
  await shot('narrow-light')
}
