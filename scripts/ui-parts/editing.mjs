// Everyday writing: the system's spell checking, folding under headings, and the counts.
export default async ({ send, check, js, until, size, click, key, type, shot, at, button, posOf, openItem, disk, agentWrites }) => {
  const note = ['---', 'title: Editing', 'tags: [a]', '---', '# Editing', '', 'Intro `cod` https://example.com/x [[auth-decision]] [site](y.md) and $x^2$ end.', '',
    '## Alpha', '', 'alpha one', '', '| A | B |', '| - | - |', '| 1 | 2 |', '', '$$', 'x+y', '$$', '', '```mermaid', 'flowchart LR', '  A --> B', '```', '', 'alpha needle', '',
    '## Beta', '', 'beta last', ''].join('\n')
  await agentWrites('notes/editing.md', note)
  await openItem('Editing')
  await click(await button('Edit'))
  await until(`document.querySelector('.cm-content')`)

  const content = `document.querySelector('.cm-content')`
  const shown = (text) => js(`return ${content}.textContent.includes(${JSON.stringify(text)})`)
  const lineOf = (text) => `[...document.querySelectorAll('.cm-line')].find(l => l.textContent.trim().startsWith(${JSON.stringify(text)}))`
  const arrowOf = (text) => `${lineOf(text)}?.querySelector('.cm-fold')`
  const textLeft = (text) => js(`const l = ${lineOf(text)}, w = document.createTreeWalker(l, 4); let n; while ((n = w.nextNode()) && !n.data.includes(${JSON.stringify(text)})); const r = document.createRange(); r.setStart(n, n.data.indexOf(${JSON.stringify(text)})); r.setEnd(n, n.data.indexOf(${JSON.stringify(text)}) + 1); const b = r.getBoundingClientRect(); return [b.x, b.y].map(Math.round).join()`)
  const clickEnd = async (text) => { await click(await posOf(lineOf(text))); await key('End') }
  const bracket = async (k, code, vk) => {
    for (const t of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type: t, key: k, code, modifiers: 10, windowsVirtualKeyCode: vk })
  }
  const saved = (has) => until(`window.__mock.read('notes/editing.md').includes(${JSON.stringify(has)})`, 8000)

  // Spelling.
  const attr = (a) => js(`return ${content}.getAttribute(${JSON.stringify(a)})`)
  check('spelling: on for a note, without autocorrect', (await attr('spellcheck')) === 'true' && (await attr('autocorrect')) === 'off' && (await attr('autocapitalize')) === 'off')
  const unchecked = (text) => js(`const w = document.createTreeWalker(${content}, 4); let n; while ((n = w.nextNode())) if (n.data.includes(${JSON.stringify(text)})) return !n.parentElement.spellcheck; return null`)
  check('spelling: code, addresses and link targets are left alone', (await unchecked('cod')) && (await unchecked('https://')) && (await unchecked('auth-decision')) && (await unchecked('Intro')) === false)
  const back = async (n) => { await clickEnd('Intro'); for (let i = 0; i < n; i++) await key('ArrowLeft') }
  await back(5)
  check('spelling: maths opened for editing is left alone', await unchecked('x^2'))
  await back(15)
  check('spelling: a link address opened for editing is left alone', await unchecked('y.md'))
  await js(`addEventListener('contextmenu', (e) => { window.__menu = !e.defaultPrevented })`)
  await click(await posOf(lineOf('Intro')), 'right')
  check('right-click keeps the native menu', await until(`window.__menu === true`))
  await key('Escape')

  // Folding with the arrow.
  await clickEnd('Editing')
  const before = await textLeft('Alpha')
  const [x, y] = await posOf(lineOf('Alpha'))
  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y })
  check('fold: the arrow shows on hover', await until(`getComputedStyle(${arrowOf('Alpha')}).opacity === '1' && ${arrowOf('Alpha')}.getAttribute('aria-label') === 'Fold section'`))
  check('fold: the arrow does not move the text', before === (await textLeft('Alpha')), before)
  await click(await posOf(arrowOf('Alpha')))
  check('fold: the section hides, up to the next heading', await until(`!${content}.textContent.includes('alpha needle') && !document.querySelector('.cm-drawn-table, .cm-drawn-mermaid, .cm-drawn-math.cm-drawn') && ${content}.textContent.includes('beta last')`))
  check('fold: … marks it and the arrow says Unfold', await js(`return ${lineOf('Alpha')}.textContent.includes('…') && ${arrowOf('Alpha')}.getAttribute('aria-label') === 'Unfold section'`))
  await clickEnd('beta last'); await type(' typed-after')
  check('fold: typing elsewhere saves and keeps every line', (await saved('typed-after')) && (await disk('notes/editing.md')) === note.replace('beta last', 'beta last typed-after'), JSON.stringify(await disk('notes/editing.md')))
  check('fold: it stays folded meanwhile', !(await shown('alpha needle')))
  await shot('editing-folded')
  await click(await posOf(arrowOf('Alpha')))
  check('fold: the arrow opens it again, with its table and diagram', await until(`${content}.textContent.includes('alpha needle') && document.querySelector('.cm-drawn-table') && document.querySelector('.cm-drawn-mermaid')`, 15000))

  // Keys.
  await clickEnd('Alpha')
  await bracket('{', 'BracketLeft', 219)
  check('fold: Ctrl+Shift+[ folds', await until(`!${content}.textContent.includes('alpha needle')`))
  await bracket('}', 'BracketRight', 221)
  check('fold: Ctrl+Shift+] unfolds', await until(`${content}.textContent.includes('alpha needle')`))
  await clickEnd('alpha one')
  await bracket('{', 'BracketLeft', 219)
  await type('Z')
  check('fold: typing after folding from inside is never hidden', await shown('Z'))
  await key('z', 2)

  // A search match inside opens the section.
  await clickEnd('Alpha'); await bracket('{', 'BracketLeft', 219)
  await key('f', 2)
  if (await until(`document.querySelector('.cm-search input[name=search]')`)) {
    await type('needle'); await key('Enter'); await key('Enter') // the field takes the text on key up
    check('fold: a search match inside unfolds', await until(`${content}.textContent.includes('alpha needle')`))
    await click(await at('.cm-search button[name=close]'))
  } else check('fold: the search panel opens', false)

  // Frontmatter is never folded as a heading.
  await click(await button('Properties'))
  check('fold: no arrow in the frontmatter', await js(`return [...document.querySelectorAll('.cm-front')].length === 4 && !document.querySelector('.cm-front .cm-fold')`))
  check('spelling: frontmatter is left alone', await unchecked('title'))
  await click(await button('Properties'))

  // Counts.
  await agentWrites('notes/count.md', '---\ntitle: not counted\n---\none two three\nfour 🙂\n')
  await openItem('not counted')
  if (!(await js(`return !!${content}`))) await click(await button('Edit'))
  const counts = () => js(`return document.querySelector('.wrap .words').textContent + ' / ' + document.querySelector('.wrap .more').textContent`)
  check('counts: words, characters and reading time, without frontmatter', await until(`document.querySelector('.wrap .words').textContent === '4 words' && document.querySelector('.wrap .more').textContent === '19 characters · 1 min read'`), await counts())
  await click(await posOf(lineOf('one two'))); await key('Home'); await key('End', 8)
  check('counts: of the selection', await until(`document.querySelector('.wrap .words').textContent === '3 words' && document.querySelector('.wrap .more').textContent === '13 characters selected'`), await counts())
  await key('End')
  check('counts: back to the whole note', await until(`document.querySelector('.wrap .words').textContent === '4 words'`), await counts())

  await agentWrites('notes/huge.md', '# Huge\n\n' + 'some words in a long line of a very long note\n\n'.repeat(23000))
  await openItem('Huge')
  if (!(await js(`return !!${content}`))) await click(await button('Edit'))
  check('counts: a 1 MB note', await until(`document.querySelector('.wrap .words').textContent === '253,001 words'`, 20000), await counts())
  await click(await posOf(lineOf('some words')))
  const times = await js(`const out = []; for (let i = 0; i < 20; i++) { const t = performance.now(); document.execCommand('insertText', false, 'a'); await new Promise(r => requestAnimationFrame(() => setTimeout(r))); out.push(performance.now() - t) } return out.sort((a, b) => a - b)`)
  check('counts: a 1 MB note still types quickly', times[10] < 100, `median ${times[10].toFixed(1)} ms`)

  // Both themes, for the screenshots.
  await openItem('Editing')
  if (!(await js(`return !!${content}`))) await click(await button('Edit'))
  await clickEnd('Alpha'); await bracket('{', 'BracketLeft', 219)
  for (const theme of ['light', 'dark']) {
    await js(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}`)
    await clickEnd('beta last')
    await shot(`editing-${theme}`)
  }
  await size(720, 480)
  await shot('editing-small')
  await size(1320, 840)
}
