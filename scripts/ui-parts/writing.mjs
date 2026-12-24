// Writing: live preview, the / menu, links and tags, tables, the reader's extras,
// pasted images, outline, side by side, and a 5,000-line note.
export default async ({ check, js, until, size, click, key, type, shot, at, button, posOf, openItem, disk, agentWrites }) => {
  const note = ['# Writing', '', 'Some **bold** and *thin* words with ==shine== and `code` and [[auth-decision]].', '', '> [!note] Mind this', '> inside the callout', '',
    '- [ ] tick me', '- a bullet', '', 'It costs $5 and $10, but $e^{i\\pi}+1=0$ holds.', '', '$$', '\\sum_{i=1}^n i', '$$', '', '```js', 'const a = "b" // c', '```', '',
    '```mermaid', 'flowchart LR', '  A[Start] --> B[Stop]', '```', '', 'A claim.[^1]', '', '[^1]: Where it comes from.', '', '## Second', '', '### Third', '', 'end'].join('\n')
  await agentWrites('notes/writing.md', note)
  await openItem('Writing')
  await check_reader()
  async function check_reader() {
    // A policy like the app's, without unsafe-eval: maths, colours and diagrams must work under it.
    await js(`const m = document.createElement('meta'); m.httpEquiv = 'Content-Security-Policy'; m.content = "script-src 'self'"; document.head.append(m)`)
    check('reader: maths is typeset', await until(`document.querySelectorAll('.prose .katex').length === 2`, 15000))
    check('reader: prices stay text', await js(`return document.querySelector('.prose').textContent.includes('$5 and $10')`))
    check('reader: diagram is drawn', await until(`document.querySelector('.prose .diagram svg')`, 30000), await js(`return document.querySelector('.prose .diagram')?.textContent.slice(0, 200)`))
    check('reader: code has colours', await until(`document.querySelector('.prose code.language-js .tok-keyword')`, 15000))
    check('reader: callout, highlight and footnote', await js(`const p = document.querySelector('.prose'); return !!p.querySelector('.callout-note .callout-title') && !!p.querySelector('mark') && !!p.querySelector('.fnref a') && !!p.querySelector('.footnote')`))
    check('reader: copy still copies the source', await js(`return document.querySelector('.diagram + .copy + pre').textContent.startsWith('flowchart LR') && document.querySelector('.prose code.language-js').textContent === 'const a = "b" // c\\n'`))
    await shot('writing-reader')
    await click(await at('.reader .outline summary')); await click(await button('Third'))
    check('reader: the outline jumps to a heading', await js(`const r = document.querySelector('.prose h3').getBoundingClientRect(); return r.top >= 0 && r.bottom <= innerHeight`))
  }

  await click(await button('Edit'))
  await click(await at('.cm-line:last-child'))
  const lineText = (has) => js(`return [...document.querySelectorAll('.cm-line')].find(l => l.textContent.includes(${JSON.stringify(has)}))?.textContent`)
  check('editor: markup hides away from the cursor', (await lineText('bold')) === 'Some bold and thin words with shine and code and auth-decision.', await lineText('bold'))
  check('editor: opening a note does not change it', (await disk('notes/writing.md')) === note)
  await shot('writing-live')
  await click(await posOfText('bold'))
  check('editor: markup shows where the cursor is', (await lineText('bold')).includes('**bold**'), await lineText('bold'))
  await click(await at('.cm-task'))
  check('editor: clicking a checkbox ticks it and saves', await until(`window.__mock.read('notes/writing.md').includes('- [x] tick me')`))
  await key('z', 2)
  check('editor: undo takes the tick back', await until(`window.__mock.read('notes/writing.md') === ${JSON.stringify(note)}`))

  async function posOfText(word) {
    return js(`const w = document.createTreeWalker(document.querySelector('.cm-content'), 4); let n; while ((n = w.nextNode())) { const i = n.data.indexOf(${JSON.stringify(word)}); if (i >= 0) { n.parentElement.scrollIntoView({ block: 'center' }); const r = document.createRange(); r.setStart(n, i + 1); r.setEnd(n, i + 2); const b = r.getBoundingClientRect(); return [b.x + 1, b.y + b.height / 2] } }`)
  }
  const end = async () => { await click(await at('.cm-content .cm-line')); await key('End', 2) } // a note may end in a drawn table
  const saved = (has) => until(`window.__mock.read('notes/writing.md').includes(${JSON.stringify(has)})`)
  const option = `[...document.querySelectorAll('.cm-tooltip-autocomplete li')]`

  await end(); await key('Enter'); await type('/')
  check('/ opens the menu', await until(`${option}.length > 10`), await js(`return ${option}.map(l => l.textContent).join()`))
  await shot('writing-slash')
  await type('to-d'); await sleep(); await key('Enter')
  await type('from the menu')
  check('/ menu inserts a to-do item', await saved('- [ ] from the menu'))
  await key('Enter'); await key('Enter')
  await type('see [['); await sleep(); await type('Validate'); await sleep(); await key('Enter')
  check('[[ completes a note link', await saved('see [[auth-decision|Validate tokens at the edge]]'))
  await type(' #au'); await sleep(); await key('Enter')
  check('#tag completes', await saved(']] #auth'))

  await key('Enter'); await type('/table'); await sleep(); await key('Enter')
  await type('Name'); await key('Tab'); await type('Qty'); await key('Tab'); await type('apples and pears'); await key('Tab'); await type('2'); await key('Tab'); await type('x')
  await key('Home', 2); await end()
  check('table: Tab moves between cells, adds a row, and columns line up', await saved('| Name             | Qty |\n| ---------------- | --- |\n| apples and pears | 2   |\n| x                |     |'), (await disk('notes/writing.md')).slice(-200))

  // Paste a URL over a selection, then an image.
  await key('Enter'); await key('Enter'); await type('docs')
  for (let i = 0; i < 4; i++) await key('ArrowLeft', 8)
  await js(`const d = new DataTransfer(); d.setData('text/plain', 'https://example.com/a'); document.querySelector('.cm-content').dispatchEvent(new ClipboardEvent('paste', { clipboardData: d, bubbles: true, cancelable: true }))`)
  check('pasting a URL over text makes a link', await saved('[docs](https://example.com/a)'))
  await end(); await key('Enter')
  await js(`const c = document.createElement('canvas'); c.width = 60; c.height = 30; const g = c.getContext('2d'); g.fillStyle = '#888'; g.fillRect(0, 0, 60, 30); const blob = await new Promise(r => c.toBlob(r)); const d = new DataTransfer(); d.items.add(new File([blob], 'shot.png', { type: 'image/png' })); document.querySelector('.cm-content').dispatchEvent(new ClipboardEvent('paste', { clipboardData: d, bubbles: true, cancelable: true }))`)
  check('pasting an image saves it and links it', await saved('![](../images/pasted.png)'))
  check('the image shows under its line', await until(`document.querySelector('.cm-picture')?.naturalWidth === 60`))
  await shot('writing-edited')
  await end(); await key('Enter'); await type('/image'); await sleep(); await key('Enter'); await sleep(); await key('Enter')
  check('/ image embeds a picture from the folder', await saved('![[pasted.png]]'), (await disk('notes/writing.md')).slice(-80))

  await click(await button('Side by side'))
  check('side by side shows a live preview', await until(`document.querySelector('.preview .prose h1') && document.querySelector('.preview .diagram svg')`, 15000))
  await js(`document.querySelector('.cm-scroller').scrollTop = 1e6`); await sleep()
  check('the preview scrolls with the editor', (await js(`return document.querySelector('.preview').scrollTop`)) > 100)
  await shot('writing-split')
  await size(720, 480)
  check('720x480: side by side fits', await js(`return document.documentElement.scrollWidth <= 720`))
  await shot('writing-split-small')
  await size(1320, 840)
  await click(await button('Side by side'))
  check('word count is shown', /^\d+ words$/.test(await js(`return document.querySelector('.wrap .words')?.textContent`)))

  // An outside change while there is unsaved text is still a conflict.
  await end(); await type(' mine'); await agentWrites('notes/writing.md', 'theirs\n')
  check('conflict is still caught', await until(`document.querySelector('.conflict')`))
  await click(await button('Load theirs'))

  await end(); await key('Enter'); await type('[[auth-decision]]'); await key('Enter'); await type('after')
  await click(await posOf(`[...document.querySelectorAll('.cm-wiki')].pop()`), 'left', 2)
  check('Ctrl+click follows a link', (await js(`return document.querySelector('.crumb')?.dataset.path`)) === 'notes/auth-decision.md')

  // 5,000 lines: time from keystroke to the next frame.
  let big = '# Big\n\n'
  for (let i = 0; i < 500; i++) big += `## Part ${i}\n\nSome **bold** and *thin* with [a link](x.md) and [[auth-decision]].\n\n- [ ] one\n- two\n\n> quoted\n\nplain line ${i}\n\n`
  await agentWrites('notes/big.md', big)
  await sleep()
  await openItem('Big')
  if (!(await js(`return !!document.querySelector('.cm-content')`))) await click(await button('Edit'))
  await click(await at('.cm-content .cm-line:nth-child(5)'))
  const times = await js(`const c = document.querySelector('.cm-content'), out = []
    for (let i = 0; i < 40; i++) { const t = performance.now(); document.execCommand('insertText', false, 'a'); c.getBoundingClientRect(); await new Promise(r => requestAnimationFrame(() => setTimeout(r))); out.push(performance.now() - t) }
    return out.sort((a, b) => a - b)`)
  const median = times[20], worst = times[39]
  check('5,000 lines: a keystroke is on screen quickly', median < 50, `median ${median.toFixed(1)} ms, worst ${worst.toFixed(1)} ms over 40 keys, ${big.split('\n').length} lines`)
  check('5,000 lines: it autosaves', await until(`window.__mock.read('notes/big.md').includes('aaaaaaaaaa')`, 6000))

  function sleep() { return new Promise((r) => setTimeout(r, 500)) }
}
