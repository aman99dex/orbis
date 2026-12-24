// Two sides with real files, a real shell and a real agent. Leaves one side and the terminal as it was: hidden, under the page.
import { existsSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

export default async ({ A, sleep, check, until, js, shot, mouse, click, btn, type, key, jump, crumb, disk, screen, says, line, agent }) => {
  const side = (p) => `[...document.querySelectorAll('.doc')].find((d) => d.querySelector('.crumb')?.dataset.path === ${JSON.stringify(p)})`
  const shown = (n) => until(() => js(`return document.querySelectorAll('.doc').length === ${n}`))
  const end = async (p) => { await click(`${side(p)}.querySelector('.cm-line:last-child')`); await key('End', 'End', 2, 35) }
  const edit = async (p) => { if (!(await js(`return !!${side(p)}.querySelector('.cm-content')`))) await key('e', 'KeyE', 2); await until(() => js(`return !!${side(p)}.querySelector('.cm-content')`)) }

  // Picked by its name: the search finds notes with these words too, and lists them first.
  const command = async (label) => {
    await key('k', 'KeyK', 2); await until(() => js(`return document.activeElement?.getAttribute('role') === 'combobox'`))
    await type(label); await click(`[...document.querySelectorAll('[role=option]')].find((o) => o.querySelector('.t')?.textContent === ${JSON.stringify(label)})`)
  }

  writeFileSync(join(A, 'Left.md'), '# Left\n\nleft text\n'); writeFileSync(join(A, 'Right.md'), '# Right\n\nright text\n')
  await until(() => js(`return document.querySelector('[role=tree]').innerText.includes('Right')`))
  await jump('Left'); await crumb('Left.md'); await jump('Right'); await crumb('Right.md')
  await command('Open to the side')
  check('the open file moves to the side and the one before comes back', await shown(2) && await js(`return !!${side('Left.md')} && !!${side('Right.md')}`))
  await edit('Right.md'); await click(`${side('Left.md')}.querySelector('.crumb')`); await edit('Left.md')
  await end('Left.md'); await type(' TYPED-LEFT'); await end('Right.md'); await type(' TYPED-RIGHT')
  check('typing on both sides reaches the disk', await until(() => disk('Left.md').includes('TYPED-LEFT') && disk('Right.md').includes('TYPED-RIGHT')))
  await sleep(500)
  const mcp = await agent(A)
  await mcp.call('orbis_append', { path: 'Left.md', content: 'FROM-AGENT\n' }); mcp.stop()
  check('an agent’s edit arrives on the side that isn’t active', await until(() => js(`return ${side('Left.md')}.innerText.includes('FROM-AGENT')`)))
  await shot('split')

  const tab = await js(`const r = [...document.querySelectorAll('.strip [role=tab]')].find((t) => t.textContent.trim() === 'Right').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]`)
  const to = await js(`const r = document.querySelector('.area').getBoundingClientRect(); return [r.x + r.width / 4, r.y + r.height / 2]`)
  await mouse('mouseMoved', ...tab); await mouse('mousePressed', ...tab, { button: 'left', clickCount: 1 })
  for (let i = 1; i <= 6; i++) await mouse('mouseMoved', tab[0] + ((to[0] - tab[0]) * i) / 6, tab[1] + ((to[1] - tab[1]) * i) / 6, { button: 'left', buttons: 1 })
  await mouse('mouseReleased', ...to, { button: 'left', clickCount: 1 })
  check('dragging its tab to the other half swaps them', await until(() => js(`return ${side('Right.md')}.getBoundingClientRect().x < ${side('Left.md')}.getBoundingClientRect().x`)))
  await command('Close this side'); await shown(1)

  await key('`', 'Backquote', 2, 192); await says('My Vault', 30000)
  await click(`document.querySelector('.terminal .screen:not(.off)')`)
  // The program itself (the file it writes at its end) and what is drawn of it are told apart.
  const wrote = (f) => until(() => existsSync(join(A, f)), 40000)
  await line('echo ("go" + "ing"); 1..100 | % { sleep -m 50 }; echo x > moved.md; echo ("all " + "survived")'); await says('going')
  await click(`document.querySelector('[aria-label="Move the terminal to the side"]')`)
  check('the terminal moves beside the file', await until(() => js(`return document.querySelector('.terminal').getBoundingClientRect().left >= document.querySelector('.body').getBoundingClientRect().right`)))
  await sleep(500); await shot('split-terminal')
  await click(`document.querySelector('[aria-label="Move the terminal to the bottom"]')`)
  check('what was running goes on through both moves', !existsSync(join(A, 'moved.md')) && await wrote('moved.md'), await screen())
  check('and all it prints is drawn', await says('all survived'), await screen())
  // Typed right before the move: the shell is still reading it when its size changes.
  await line('echo x > typed.md; echo ("typed " + "whole")')
  await click(`document.querySelector('[aria-label="Move the terminal to the side"]')`); await sleep(500)
  await click(`document.querySelector('[aria-label="Move the terminal to the bottom"]')`)
  check('a command typed right before a move still runs', await wrote('typed.md'), await screen()); await shot('split-typed')
  check('and what it prints is drawn', await says('typed whole'), await screen())
  await key('`', 'Backquote', 2, 192) // hidden again
}
