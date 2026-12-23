// Pasting from the web, drawn maths, diagrams and tables, text size, focus mode, the
// shortcuts sheet and the quick-capture box.
export default async ({ send, check, js, until, size, click, key, type, shot, at, button, posOf, openItem, disk, agentWrites }) => {
  const note = ['# Drawn', '', 'Money $5 and $10, maths $e^{i\\pi}+1=0$ here.', '', '$$', '\\sum_{i=1}^n i', '$$', '', '| Name | Qty |', '| --- | --- |', '| apple | 2 |', '', '```mermaid', 'flowchart LR', '  A[Start] --> B[Stop]', '```', '', '```', '$$', 'not maths', '$$', '```', '', 'end'].join('\n')
  await agentWrites('notes/drawn.md', note)
  await openItem('Drawn')
  await click(await button('Edit'))
  await click(await at('.cm-line:last-child'))
  check('maths is drawn in the editor', await until(`document.querySelectorAll('.cm-content .katex').length === 2`, 15000))
  check('a table is drawn in the editor', await until(`document.querySelector('.cm-drawn-table table td')?.textContent === 'apple'`))
  check('a diagram is drawn in the editor', await until(`document.querySelector('.cm-drawn-mermaid svg')`, 30000))
  check('fenced text stays text', await js(`return document.querySelector('.cm-content').textContent.includes('not maths') && document.querySelectorAll('.cm-drawn').length === 4`))
  await shot('capture-drawn')
  const source = () => js(`return [...document.querySelectorAll('.cm-line')].map(l => l.textContent).join('\\n')`)
  await click(await at('.cm-drawn-table'))
  check('clicking a table shows its source', (await source()).includes('| apple | 2 |'))
  await click(await at('.cm-line:last-child'))
  // Up from the end: the arrows step into a block instead of over it.
  for (let i = 0; i < 8; i++) await key('ArrowUp')
  check('the arrow keys step into a block', (await source()).includes('flowchart LR'), (await source()).slice(-200))
  check('drawing never changes the file', (await disk('notes/drawn.md')) === note)

  const paste = (html, text, shift = false) => js(`const c = document.querySelector('.cm-content')
    ${shift ? `c.dispatchEvent(new KeyboardEvent('keydown', { key: 'V', ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }))` : ''}
    const d = new DataTransfer(); d.setData('text/html', ${JSON.stringify(html)}); d.setData('text/plain', ${JSON.stringify(text)})
    c.dispatchEvent(new ClipboardEvent('paste', { clipboardData: d, bubbles: true, cancelable: true }))`)
  const end = async () => { await click(await at('.cm-line:last-child')); await key('End', 2); await key('Enter') }
  await end()
  await paste('<style>p{}</style><h2>Title</h2><p>A <a href="https://example.com/x">link</a> and <b>bold</b>.<script>alert(1)</script><img src="https://t.example/p.gif" width="1" height="1"></p><ul><li>one<ul><li>two</li></ul></li></ul><table><tr><td>a</td><td>b|c</td></tr><tr><td>1</td><td>2</td></tr></table><blockquote>said</blockquote><pre><code>x = 1</code></pre>', 'Title')
  const want = '## Title\n\nA [link](https://example.com/x) and **bold**.\n\n- one\n  - two\n\n| a | b\\|c |\n| --- | --- |\n| 1 | 2 |\n\n> said\n\n```\nx = 1\n```'
  check('pasted web text becomes Markdown', await until(`window.__mock.read('notes/drawn.md').includes(${JSON.stringify(want)})`), JSON.stringify((await disk('notes/drawn.md')).slice(note.length)))
  await end(); await paste('<div style="font-family: monospace"><div><span style="color:#00f">const</span> a_b = 1</div></div>', 'const a_b = 1')
  check('code from an editor stays plain', await until(`window.__mock.read('notes/drawn.md').endsWith('\\nconst a_b = 1')`))
  await end(); await paste('<p><b>loud</b></p>', 'loud', true)
  check('Ctrl+Shift+V pastes plain', await until(`window.__mock.read('notes/drawn.md').endsWith('\\nloud')`), JSON.stringify((await disk('notes/drawn.md')).slice(-30)))

  const font = () => js(`return parseFloat(getComputedStyle(document.querySelector('.cm-scroller')).fontSize)`)
  const normal = await font()
  await key('=', 2); await key('=', 2)
  check('Ctrl+= makes note text larger', (await font()) > normal + 2, `${normal} -> ${await font()}`)
  await key('0', 2)
  check('Ctrl+0 puts it back', (await font()) === normal)
  await key('F', 10)
  check('focus mode hides the sidebar', await js(`return getComputedStyle(document.querySelector('aside.side')).display === 'none'`))
  await shot('capture-focus')
  await key('F', 10)
  check('and brings it back', await js(`return getComputedStyle(document.querySelector('aside.side')).display !== 'none'`))
  const before = await disk('notes/drawn.md')
  await key('/', 2)
  check('Ctrl+/ lists the shortcuts, without touching the note', await until(`document.querySelector('dialog[open] #keys-title')`) && (await disk('notes/drawn.md')) === before)
  await shot('capture-keys')
  await size(720, 480)
  check('720x480: the list fits', await js(`const r = document.querySelector('dialog[open]').getBoundingClientRect(); return r.width <= 720 && r.height <= 480`))
  await size(1320, 840)
  await key('/', 2)

  await click(await at('.gear'))
  check('settings offer the capture shortcut', await js(`return [...document.querySelectorAll('[role="menuitemradio"]')].some(b => b.textContent.includes('Shift Space') && b.getAttribute('aria-checked') === 'true')`))
  await shot('capture-settings')
  await key('Escape')

  // 5,000 lines with blocks: time from keystroke to the next frame.
  let big = '# Heavy\n\n'
  for (let i = 0; i < 360; i++) big += `## Part ${i}\n\nSome **bold** with $x_${i}$ and [a link](x.md).\n\n| a | b |\n| - | - |\n| ${i} | 2 |\n\n$$\ny = ${i}\n$$\n\nplain line ${i}\n\n`
  await agentWrites('notes/heavy.md', big)
  await new Promise((r) => setTimeout(r, 500))
  await openItem('Heavy')
  if (!(await js(`return !!document.querySelector('.cm-content')`))) await click(await button('Edit'))
  await click(await at('.cm-content .cm-line:nth-child(3)'))
  const times = await js(`const c = document.querySelector('.cm-content'), out = []
    for (let i = 0; i < 40; i++) { const t = performance.now(); document.execCommand('insertText', false, 'a'); c.getBoundingClientRect(); await new Promise(r => requestAnimationFrame(() => setTimeout(r))); out.push(performance.now() - t) }
    return out.sort((a, b) => a - b)`)
  check('5,000 lines of blocks: typing stays smooth', times[20] < 50, `median ${times[20].toFixed(1)} ms, worst ${times[39].toFixed(1)} ms, ${big.split('\n').length} lines`)

  // The box itself, as the capture window loads it.
  await js(`location.hash = 'capture'; location.reload()`).catch(() => {})
  await until(`document.querySelector('textarea[aria-label="Add to today’s note"]')`, 15000)
  await size(460, 170)
  await click(await at('textarea'))
  await type('call Sam'); await key('Enter', 8)
  await shot('capture-box')
  await type('tomorrow'); await key('Enter')
  const day = await js(`return new Date().toLocaleDateString('sv')`)
  check('quick capture adds a timed line to today', await until(`/\\n- \\d\\d:\\d\\d call Sam\\n  tomorrow\\n$/.test(window.__mock.read('notes/daily/${day}.md'))`), JSON.stringify(await disk(`notes/daily/${day}.md`)))
  await size(1320, 840)
}
