// Code help in the real app: rust-analyzer if this computer has a working one, else what is said without it.
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const works = () => { try { return execFileSync('rust-analyzer', ['--version'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim() } catch { return '' } }
const running = () => process.platform !== 'win32' ? 0 : (execFileSync('tasklist', ['/FI', 'IMAGENAME eq rust-analyzer.exe'], { encoding: 'utf8' }).match(/rust-analyzer\.exe/g) ?? []).length

export default async ({ A, sleep, check, until, js, shot, mouse, click, btn, type, key, jump, crumb }) => {
  const crate = join(A, 'Crab é 1')
  mkdirSync(join(crate, 'src'), { recursive: true })
  writeFileSync(join(crate, 'Cargo.toml'), '[package]\nname = "crab"\nversion = "0.1.0"\nedition = "2021"\n\n[[bin]]\nname = "crab"\npath = "src/crabmain.rs"\n')
  writeFileSync(join(crate, 'src/helpers.rs'), '/// Adds one.\npub fn helper(n: u32) -> u32 {\n    n + 1\n}\n')
  writeFileSync(join(crate, 'src/crabmain.rs'), 'mod helpers;\n\nfn main() {\n    let total = helpers::helper(2);\n    println!("{total}");\n}\n')
  await until(() => js(`return document.querySelector('[role=tree]').innerText.includes('Crab')`), 10000)
  const status = () => js(`return document.querySelector('.wrap .status')?.textContent ?? ''`)
  const error = () => js(`return document.querySelector('.error')?.textContent ?? ''`)
  const wordAt = (word) => js(`const w = document.createTreeWalker(document.querySelector('.cm-content'), 4); let n; while ((n = w.nextNode())) { const i = n.data.search(/\\b${word}\\b/); if (i >= 0) { const r = document.createRange(); r.setStart(n, i); r.setEnd(n, i + ${word.length}); const b = r.getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2] } }`)
  const press = async () => {
    await click(btn('Turn on code help'))
    await sleep(500)
    if (await js(`return !!document.querySelector('dialog[open] #trust-title')`)) {
      await until(() => js(`return !document.querySelector('dialog[open] button:disabled')`))
      await click(btn('Yes, I trust it'))
    }
  }

  const before = running(), main = 'Crab é 1/src/crabmain.rs'
  await jump('crabmain'); await crumb(main)
  await until(async () => (await status()).includes('Turn on code help')); await sleep(1500)
  check('code help: opening a file starts no server', running() === before && (await status()).includes('Turn on code help'), await status())
  await press()

  const version = works()
  if (!version) {
    check('code help: with no working rust-analyzer it says so', await until(async () => /Install rust-analyzer|isn’t installed yet|rust-analyzer stopped/.test(await error()), 20000), await error())
    await shot('code-help-none')
    console.log('SKIP  the rest of code help: rust-analyzer does not work on this computer')
    return
  }
  check('code help: a press starts it', await until(async () => (await status()).includes('Code help: on'), 40000), `${version}; ${await error()}`)
  // Its first look at the project takes a while; an error in unsaved text shows it is done.
  const at = await wordAt('total'), left = { button: 'left', clickCount: 1 }
  for (const t of ['mousePressed', 'mouseReleased']) await mouse(t, ...at, left)
  await key('End', 'End', 0, 35); await key('Enter', 'Enter', 0, 13); await type('let wrong: u32 = "text";')
  check('code help: an error shows as you type', await until(() => js(`return !!document.querySelector('.cm-lintRange-error')`), 120000))
  await key('Enter', 'Enter', 0, 13); await type('helpers::hel')
  await key(' ', 'Space', 2, 32)
  check('code help: completion', await until(() => js(`return document.querySelector('.cm-tooltip-autocomplete')?.textContent.includes('helper')`), 20000))
  await shot('code-help'); await key('Escape', 'Escape', 0, 27)
  const name = await wordAt('helper')
  await mouse('mouseMoved', name[0] - 30, name[1] + 50); await mouse('mouseMoved', ...name)
  check('code help: pointing at a name explains it', await until(() => js(`return document.querySelector('.cm-lsp-hover-tooltip')?.textContent.includes('Adds one')`), 20000))
  await shot('code-help-hover')
  for (const t of ['mousePressed', 'mouseReleased']) await mouse(t, ...name, { ...left, modifiers: 2 })
  check('code help: Ctrl+click opens the definition', await crumb('Crab é 1/src/helpers.rs'), `${await error()} ${await status()}`); await shot('code-help-definition')
  // Its own look at the project builds it.
  if (await until(() => existsSync(join(crate, 'target')), 60000)) {
    await sleep(2500)
    check('code help: the folder it builds into is not listed', !(await js(`return [...document.querySelectorAll('[role=treeitem]')].some((e) => e.textContent.trim() === 'target')`)))
  } else console.log('SKIP  code help: it built nothing, so there is no target folder to hide')
  await click(btn('Code help: on'))
  check('code help: turning it off ends the server', await until(() => running() === before, 10000), `${before} before, ${running()} now`)
}
