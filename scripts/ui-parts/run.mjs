// Run code, against the mock: files, a note's code blocks when read and edited, keeping what was
// printed, a missing language, and the command a folder runs a kind of file with.
export default async ({ check, js, until, size, click, key, type, shot, at, button, menuItem, agentWrites, disk, openItem, posOf, load }) => {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
  const ran = () => js(`return window.__mock.ran.map((r) => r.words.join(' '))`)
  const last = async () => (await ran()).at(-1)
  const count = async () => (await ran()).length
  const set = (what) => js(what)
  const dialog = () => js(`return document.querySelector('dialog.run-dialog[open]')?.innerText ?? ''`)
  const runButton = `document.querySelector('.tools .run > button')`
  const tabs = () => js(`return [...document.querySelectorAll('.terminal [role=tab]')].map((t) => t.textContent).join()`)

  const note = '# Blocks\n\nFirst:\n\n```python\nprint("one")\n```\n\n```output\nold\n```\n\nSecond:\n\n```js\nconsole.log(2)\n```\n\n> ```sh\n> echo quoted\n> ```\n\n```text\nplain\n```\n\nThe end.\n'
  await agentWrites('src/tool.py', 'print("hi")\n')
  await agentWrites('src/a b.js', 'console.log(1)\n')
  await agentWrites('src/script.rb', 'puts 1\n')
  await agentWrites('src/main.rs', 'fn main() {}\n')
  await agentWrites('src/style.css', 'a {}\n')
  await agentWrites('notes/blocks.md', note)
  await sleep(600)

  await openItem('tool.py')
  check('a Python file has a Run button', await until(runButton))
  check('opening it ran nothing and asked nothing', (await count()) === 0 && !(await js(`return !!document.querySelector('dialog[open]')`)))
  await click(await at('.tools .run > button'))
  check('the first Run asks for trust, showing the command', await until(`document.querySelector('dialog[open] #trust-title')`) && (await js(`return document.querySelector('#trust-why code')?.textContent`)) === 'python ./src/tool.py' && (await count()) === 0)
  await key('Escape')
  check('no means nothing runs', (await count()) === 0)
  await click(await at('.tools .run > button'))
  await until(`document.querySelector('dialog[open] #trust-title')`); await until(`!document.querySelector('dialog[open] button:disabled')`); await click(await button('Yes, I trust it'))
  check('yes runs it with python, from the folder, the path starting ./', await until(`window.__mock.ran.length === 1`, 10000) && (await last()) === 'python ./src/tool.py', await last())
  await until(`document.querySelector('.terminal [role=tab]')?.textContent.includes('(done)')`)
  await shot('file')
  await click(await at('.cm-line')); await key('End'); await type('#typed')
  await click(await at('.tools .run > button'))
  check('Run again reuses the tab, and saves first', await until(`window.__mock.ran.length === 2`) && (await disk('src/tool.py')).includes('#typed') && (await until(`document.querySelectorAll('.terminal [role=tab]').length === 1`)), await tabs())

  await openItem('a b.js'); await click(await at('.tools .run > button'))
  check('a Node file runs with node; a space in the name is just a space', await until(`window.__mock.ran.length === 3`) && JSON.stringify(await js(`return window.__mock.ran[2].words`)) === '["node","./src/a b.js"]', await last())
  await openItem('style.css')
  check('a file that can’t be run has no Run button', !(await js(`return !!${runButton}`)))

  await openItem('script.rb'); await click(await at('.tools .run > button'))
  check('a missing language is named, and nothing runs', await until(`document.querySelector('dialog.run-dialog[open]')`) && (await dialog()).includes('Ruby isn’t installed') && (await dialog()).includes('ruby') && (await count()) === 3, await dialog())
  await shot('missing')
  await click(await button('Close'))
  await openItem('main.rs'); await click(await at('.tools .run > button'))
  check('a .rs file outside a cargo project says so', await until(`document.querySelector('dialog.run-dialog[open]')`) && (await dialog()).includes('Cargo.toml') && (await count()) === 3, await dialog())
  await key('Escape')
  await agentWrites('src/Cargo.toml', '[package]\nname = "x"\n'); await set(`window.__mock.programs.push('cargo', 'uv', 'bash')`); await sleep(400)
  await click(await at('.tools .run > button'))
  check('in one, it runs cargo on that project', await until(`window.__mock.ran.length === 4`) && (await last()) === 'cargo run --manifest-path ./src/Cargo.toml', await last())

  // The folder's own command, from the menu beside Run.
  const change = async (command) => {
    await click(await at('.tools .run .more')); await click(await menuItem('Change command…'))
    await until(`document.querySelector('dialog.run-dialog[open] input')`)
    await key('a', 2); await type(command)
    await key('Enter')
  }
  await openItem('tool.py')
  await click(await at('.tools .run .more')); await click(await menuItem('Change command…'))
  check('the form starts from the usual command', await until(`document.querySelector('dialog.run-dialog[open] input')?.value === 'python3 {file}'`))
  await shot('change')
  await key('Escape')
  await change('uv run {file}'); await click(await at('.tools .run > button'))
  check('a changed command is used', await until(`window.__mock.ran.length === 5`) && (await last()) === 'uv run ./src/tool.py', await last())
  await change('nothere {file}'); await click(await at('.tools .run > button'))
  check('and if its program is missing, that is named', await until(`document.querySelector('dialog.run-dialog[open]')`) && (await dialog()).includes('nothere isn’t installed'), await dialog())
  await key('Escape')
  await click(await at('.tools .run .more')); await click(await menuItem('Change command…'))
  await click(await button('Use the usual one')); await sleep(200)
  await click(await at('.tools .run > button'))
  check('the usual one can be had back', await until(`window.__mock.ran.length === 6`) && (await last()) === 'python ./src/tool.py', await last())

  await click(await at('.cm-line')) // the shell has the keyboard after a run, and its own Ctrl+K
  await key('k', 2); await type('run tool'); await key('Enter')
  check('the palette runs the open file', await until(`window.__mock.ran.length === 7`), await last())

  // Code blocks, reading.
  await openItem('Blocks')
  const blocks = () => js(`return [...document.querySelectorAll('.prose .code')].map((c) => (c.querySelector('.run-block') ? 'run' : '-') + (c.querySelector('.run-block button:nth-child(2):not([hidden])') ? '+keep' : '')).join()`)
  check('code blocks that can run get a button, others none', await until(`document.querySelectorAll('.prose .run-block').length === 3`), await blocks())
  const before = await disk('notes/blocks.md')
  const blockRun = (n) => posOf(`document.querySelectorAll('.prose .run-block')[${n}]?.querySelector('button')`)
  const keepAt = (n) => posOf(`document.querySelectorAll('.prose .run-block')[${n}]?.querySelector('button:nth-child(2):not([hidden])')`)
  await click(await blockRun(0))
  check('a block runs from a file of its own', await until(`window.__mock.ran.length === 8`) && /^python \/tmp\/orbis-run\/snippet-1\.py$/.test(await last()) && (await js(`return window.__mock.snippets[0].code`)) === 'print("one")\n', await last())
  check('and then offers to keep the output, changing nothing yet', await until(`document.querySelector('.prose .run-block button:nth-child(2):not([hidden])')`) && (await disk('notes/blocks.md')) === before, await blocks())
  await shot('block-ran')
  await click(await keepAt(0))
  check('Keep output replaces the old output block below', await until(`window.__mock.read('notes/blocks.md').includes('\`\`\`output\\nran python /tmp/orbis-run/snippet-1.py\\n\`\`\`\\n\\nSecond:')`) && !(await disk('notes/blocks.md')).includes('old'), await disk('notes/blocks.md'))
  check('the note shows it and the offer is gone', await until(`document.querySelector('.prose').innerText.includes('ran python') && !document.querySelector('.prose .run-block button:nth-child(2):not([hidden])')`))

  await click(await blockRun(2))
  await until(`window.__mock.ran.length === 9`)
  await click(await keepAt(2))
  check('in a quote, the output stays in the quote', await until(`window.__mock.read('notes/blocks.md').includes('> echo quoted\\n> \`\`\`\\n> \`\`\`output\\n> ran bash /tmp/orbis-run/snippet-2.sh\\n> \`\`\`\\n')`), await disk('notes/blocks.md'))

  // Output with backticks of its own, by way of a command that prints them.
  await set(`window.__mock.runCommands = { js: "node '\`\`\`' {file}" }`)
  await click(await blockRun(1)); await until(`window.__mock.ran.length === 10`)
  await click(await keepAt(1))
  check('output holding backticks can’t break out of its block', await until(`window.__mock.read('notes/blocks.md').includes('\`\`\`\`output\\nran node \`\`\` /tmp/orbis-run/snippet-3.js\\n\`\`\`\`\\n')`) && (await disk('notes/blocks.md')).includes('The end.'), await disk('notes/blocks.md'))
  await set(`window.__mock.runCommands = {}`)

  // A change on disk after the run: the block is not there as it ran, so nothing is written.
  await click(await blockRun(1)); await until(`window.__mock.ran.length === 11`)
  await until(`document.querySelector('.prose .run-block button:nth-child(2):not([hidden])')`)
  await agentWrites('notes/blocks.md', (await disk('notes/blocks.md')).replace('console.log(2)', 'console.log(3)')); await sleep(600)
  check('a block changed since it ran offers nothing to keep', await until(`document.querySelector('.prose').innerText.includes('console.log(3)')`) && !(await js(`return !!document.querySelector('.prose .run-block button:nth-child(2):not([hidden])')`)), await blocks())

  // While editing.
  await agentWrites('notes/blocks.md', note); await sleep(600)
  await click(await button('Edit'))
  // The js block's output from above is still waiting: the editor once drew a blank page then.
  const drawn = () => js(`return document.querySelector('.cm-content')?.textContent ?? ''`)
  check('with output waiting, the editor shows the text and the buttons', (await until(`document.querySelectorAll('.cm-content .run-block').length === 3 && document.querySelector('.cm-content .run-block button:nth-child(2):not([hidden])')`)) && (await drawn()).includes('First:') && (await drawn()).includes('The end.'), await drawn())
  await click(await button('Side by side')); await sleep(600)
  check('and side by side', (await drawn()).includes('The end.') && (await js(`return document.querySelector('.preview .prose')?.textContent.includes('The end.')`)), await drawn())
  await shot('side-by-side')
  await click(await button('Side by side')); await sleep(300)
  await click(await posOf(`[...document.querySelectorAll('.cm-line')].find((l) => l.textContent === 'The end.')`)); await key('End'); await type(' UNSAVED')
  const n = await count()
  await click(await posOf(`document.querySelectorAll('.cm-content .run-block')[0].querySelector('button')`))
  check('Run in the editor runs the block', await until(`window.__mock.ran.length === ${n + 1}`) && /snippet-\d+\.py$/.test(await last()), await last())
  check('and offers to keep', await until(`document.querySelector('.cm-content .run-block button:nth-child(2):not([hidden])')`))
  await shot('editor')
  await click(await posOf(`[...document.querySelectorAll('.cm-line')].find((l) => l.textContent.startsWith('The end.'))`)); await key('End'); await type(' MORE')
  const keep = `document.querySelector('.cm-content .run-block button:nth-child(2):not([hidden])')`
  await posOf(keep); await sleep(400) // the editor may still be settling after the scroll
  await click(await posOf(keep))
  check('Keep output writes it with what was typed meanwhile', await until(`(window.__mock.read('notes/blocks.md') ?? '').includes('\`\`\`output\\nran python') && window.__mock.read('notes/blocks.md').includes('The end. UNSAVED MORE')`, 8000) && !(await disk('notes/blocks.md')).includes('old') && !(await js(`return !!document.querySelector('.conflict')`)), await disk('notes/blocks.md'))
  await key('z', 2)
  check('and Ctrl+Z takes it out again', await until(`window.__mock.read('notes/blocks.md').includes('old')`, 8000))

  // A run that fails says so on its tab, and what it printed can still be kept.
  await set(`window.__mock.runCommands = { py: 'python fail {file}' }`)
  await click(await button('Read')); await sleep(500)
  await click(await blockRun(0))
  check('a failed run is marked (failed)', await until(`[...document.querySelectorAll('.terminal [role=tab]')].some((t) => t.textContent.includes('(failed)'))`))
  await set(`window.__mock.runCommands = {}`)

  // Dark, and the smallest window.
  await set(`document.documentElement.dataset.theme = 'dark'`); await click(await button('Read')); await sleep(500)
  await click(await blockRun(0)); await until(`document.querySelector('.prose .run-block button:nth-child(2):not([hidden])')`); await sleep(300)
  await shot('dark')
  await size(720, 480); await sleep(400)
  await openItem('tool.py'); await sleep(400)
  check('720x480: the Run button is on screen', await js(`const r = ${runButton}.getBoundingClientRect(); return r.right <= 720 && r.width > 0 && document.documentElement.scrollWidth <= 720`))
  await shot('small')
  await click(await at('.tools .run .more')); await shot('small-menu'); await click(await menuItem('Change command…')); await sleep(300); await shot('small-change'); await key('Escape')

  await load()
  // A block in a folder not yet trusted: the question shows the command before anything runs.
  await size(1320, 840); await agentWrites('notes/blocks.md', note); await sleep(600); await openItem('Blocks'); await click(await posOf(`document.querySelector('.prose .run-block button')`))
  check('a block asks too, showing what would run', (await until(`document.querySelector('#trust-why code')?.textContent.includes('snippet-')`)) && (await count()) === 0)
  await shot('trust-block'); await key('Escape')
  check('nothing runs after a restart by itself', (await count()) === 0)
}
