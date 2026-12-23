// Slides, the presenter view and exports.
const talk = `---
tags: talk
---
# Orbis talk

Note: welcome everyone

---

## Two columns

Left side
<!-- step -->
Then this

|||

+ first point
+ second point

<!-- notes: remember the demo -->

---

## Code and a table

\`\`\`js
const answer = 42
\`\`\`

| a | b |
|---|---|
| 1 | 2 |

---

![pic](pic.png)

---

## Tasks

- [ ] one
`

export default async ({ send, check, js, until, size, click, key, type, shot, at, openItem, agentWrites, disk }) => {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
  const count = () => js(`return document.querySelector('.deck .count')?.textContent`)
  const visible = (text) => js(`const e = [...document.querySelectorAll('.deck .stage .slide *')].filter(e => e.textContent.trim() === ${JSON.stringify(text)}).pop(); return !!e && getComputedStyle(e).visibility === 'visible'`)
  const command = async (label) => { await key('k', 2); await type(label); await sleep(300); await key('Enter'); await sleep(800) }

  await agentWrites('notes/talk.md', talk)
  await sleep(500)
  await key('k', 2); await type('Orbis talk'); await sleep(300); await key('Enter'); await sleep(500)
  await key('F5'); await sleep(600)
  check('the first slide is a centred title without its note', (await js(`return !!document.querySelector('.deck .slide.layout-title') && !document.querySelector('.deck .stage').innerText.includes('welcome')`)))
  await shot('presenting-title')

  await key('s')
  check('S with one screen shows the notes over the slide', await js(`return document.querySelector('.deck .notes')?.innerText.includes('welcome everyone')`))
  await key('s')

  await key('ArrowRight')
  check('||| makes two columns under one heading', await js(`return document.querySelectorAll('.deck .stage .col').length === 2 && !!document.querySelector('.deck .stage .slide > h2')`))
  check('steps and + items start hidden', !(await visible('Then this')) && !(await visible('first point')))
  await key('ArrowRight')
  check('one press reveals one step', (await visible('Then this')) && !(await visible('first point')) && (await count()) === '2 / 5')
  await key('PageDown'); await key(' ')
  check('clicker keys reveal the + items', (await visible('second point')) && (await count()) === '2 / 5')
  await shot('presenting-columns')
  await key('PageDown')
  check('after the last step comes the next slide', (await count()) === '3 / 5', await count())
  await key('PageUp')
  check('going back shows the slide fully revealed', (await count()) === '2 / 5' && (await visible('second point')))

  await key('b'); check('B blacks the screen', await js(`return !!document.querySelector('.deck .black')`))
  await key('ArrowRight'); check('a key brings it back without moving', !(await js(`return !!document.querySelector('.deck .black')`)) && (await count()) === '2 / 5')

  await key('4'); await key('Enter')
  check('a number and Enter jump to that slide', (await count()) === '4 / 5', await count())
  check('a lone image fills the slide', await js(`return !!document.querySelector('.deck .slide.layout-image img')`))

  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 500, y: 300 }); await sleep(400)
  check('moving the mouse shows the controls', await js(`return getComputedStyle(document.querySelector('.deck .bar')).opacity === '1'`))
  await sleep(3000)
  check('they and the cursor hide again', await js(`return getComputedStyle(document.querySelector('.deck .bar')).opacity === '0' && getComputedStyle(document.querySelector('.deck')).cursor === 'none'`))

  await key('l'); await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 620, y: 310 }); await sleep(200)
  check('L shows a laser dot at the pointer', await js(`const r = document.querySelector('.dot-laser')?.getBoundingClientRect(); return !!r && Math.abs(r.x + 8 - 620) < 2`))
  await key('p')
  await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: 300, y: 300, button: 'left', buttons: 1, clickCount: 1 })
  for (let x = 320; x <= 500; x += 30) await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y: 340, button: 'left', buttons: 1 })
  await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 500, y: 340, button: 'left', clickCount: 1 }); await sleep(300)
  check('P draws on the slide without advancing', (await js(`return document.querySelector('.deck .ink path')?.getAttribute('d').includes('L')`)) && (await count()) === '4 / 5')
  await shot('presenting-pen')
  await key('c'); check('C clears the drawing', await js(`return !document.querySelector('.deck .ink path')`))
  await key('Escape'); check('Esc puts the pen away first', await js(`return !!document.querySelector('.deck') && !document.querySelector('.ink.on')`))

  await key('o'); await sleep(500)
  check('O shows every slide', (await js(`return document.querySelectorAll('.deck .grid > button').length`)) === 5)
  await shot('presenting-overview')
  await click(await at('.deck .grid > button:nth-child(3)'))
  check('clicking one jumps there', (await count()) === '3 / 5' && !(await js(`return !!document.querySelector('.deck .grid')`)))
  await key('?', 8); check('? lists the keys', await js(`return !!document.querySelector('.deck .help')`)); await shot('presenting-help'); await key('Escape')

  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 500, y: 320 })
  await js(`document.querySelector('[aria-label="Theme"]').focus()`)
  for (const ch of 'blue') await send('Input.dispatchKeyEvent', { type: 'keyDown', key: ch, text: ch })
  await sleep(700)
  check('choosing a theme writes only the theme line', (await disk('notes/talk.md')) === talk.replace('---\n', '---\ntheme: blueprint\n'), JSON.stringify((await disk('notes/talk.md')).slice(0, 60)))
  check('and paints the slides', await js(`return getComputedStyle(document.querySelector('.deck')).backgroundColor === 'rgb(10, 70, 158)'`))
  await shot('presenting-theme')

  // The presenter view, in a frame so that its clicks and keys can be real ones too.
  await js(`const f = document.createElement('iframe'); f.id = 'pv'; f.src = location.pathname + '#presenter'; f.style.cssText = 'position:fixed;inset:0;width:100%;height:100%;z-index:99;border:0'; document.body.append(f)`)
  const pv = (expr) => js(`const d = document.querySelector('#pv').contentDocument; return ${expr}`)
  await until(`document.querySelector('#pv').contentDocument.querySelector('.current .slide')`, 10000)
  await sleep(600)
  check('the presenter view shows the slide, the next one and the count', (await pv(`d.querySelector('.current .slide').innerText.includes('Code and a table') && !!d.querySelector('aside .slide') && d.querySelector('.count').textContent === '3 / 5'`)))
  const pvAt = (sel) => pv(`(() => { const r = d.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2] })()`)
  await click(await pvAt('nav .primary'))
  check('Next in the presenter view moves the audience', (await count()) === '4 / 5', await count())
  await key('ArrowLeft')
  check('keys there move both', (await count()) === '3 / 5' && (await pv(`d.querySelector('.count').textContent`)) === '3 / 5')
  await click(await pvAt('.current')); await key('1'); await key('Enter'); await sleep(300)
  check('its notes follow the slide', await pv(`d.querySelector('.notes .text').innerText.includes('welcome everyone')`))
  const t1 = await pv(`d.querySelector('.timer').textContent`)
  await click(await pvAt('header button'))
  const t2 = await pv(`d.querySelector('.timer').textContent`); await sleep(1500)
  check('the timer runs and pauses', t1 !== '' && t2 === (await pv(`d.querySelector('.timer').textContent`)), `${t1} ${t2}`)
  await shot('presenting-presenter')
  await size(720, 480); await shot('presenting-presenter-small')
  await js(`document.querySelector('#pv').remove()`)
  await shot('presenting-small')
  await size(1320, 840)
  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 600, y: 300 })
  await click(await at('.deck .bar button:last-child'))
  check('Exit closes the talk', !(await js(`return !!document.querySelector('.deck')`)))

  await command('Export as HTML')
  await until('window.__mock.exported', 20000)
  const out = await js(`return window.__mock.exported`)
  check('HTML export is one file with no script and no slide comments', out?.name === 'talk.html' && out.html.includes('default-src') && !/<script/i.test(out.html) && !out.html.includes('remember the demo') && out.html.replace(/<[^>]+>/g, '').includes('const answer'), out?.name)
  check('its fonts are inside', !!out && !/url\("(?!data:)/.test(out.html))

  await js(`window.print = () => {}`)
  const pdf = async (label, name) => {
    await command(label); await sleep(800)
    const r = await send('Page.printToPDF', { preferCSSPageSize: true, printBackground: true })
    const bytes = Buffer.from(r.result.data, 'base64').toString('latin1')
    if (process.env.KEEP_PDF) (await import('node:fs')).writeFileSync(`${process.env.KEEP_PDF}-${name}.pdf`, Buffer.from(r.result.data, 'base64'))
    return { pages: (bytes.match(/\/Type\s*\/Page(?!s)/g) ?? []).length, width: Math.round(Number(bytes.match(/\/MediaBox\s*\[0 0 ([\d.]+)/)?.[1])) }
  }
  const slidesPdf = await pdf('Export slides as PDF', 'presenting-print-slides')
  check('slides print one per landscape page', slidesPdf.pages === 5 && slidesPdf.width === 960, JSON.stringify(slidesPdf))
  const notePdf = await pdf('Export as PDF', 'presenting-print-note')
  check('a note prints as A4 pages', notePdf.pages >= 1 && notePdf.width === 595, JSON.stringify(notePdf))
}
