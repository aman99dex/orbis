// The Git pane of the real app over a real repository, started from the pane in the test's own folder.
import { execFileSync } from 'node:child_process'
import { appendFileSync, existsSync, unlinkSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

export default async ({ A, sleep, check, until, js, shot, click, btn, type, jump, crumb, disk }) => {
  const git = (...a) => execFileSync('git', a, { cwd: A, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] })
  const has = (t) => until(() => js(`return document.querySelector('.git')?.innerText.includes(${JSON.stringify(t)})`), 15000)
  const files = () => js(`return [...document.querySelectorAll('.git li button')].map((b) => b.dataset.path)`)
  const box = (p) => `document.querySelector('.git input[aria-label=${JSON.stringify('Commit ' + p)}]')`
  const message = `document.querySelector('.commit textarea')`, commit = `document.querySelector('.commit .primary')`
  const ready = () => until(() => js(`return ${commit}?.disabled === false`), 10000)

  await jump('git changes')
  // Another part may have trusted the folder already.
  if (await until(() => js(`return !!(${btn('Show changes')}) || document.querySelector('.git')?.innerText.includes('repository')`)) && (await js(`return !!(${btn('Show changes')})`))) {
    await click(btn('Show changes'))
    await until(() => js(`return document.querySelector('dialog[open] #trust-title') && !document.querySelector('dialog[open] button:disabled')`))
    await click(btn('Yes, I trust it'))
  }
  check('git: a plain folder is said to be one', await has('isn’t a Git repository') && !existsSync(join(A, '.git')))
  await click(btn('Start a repository here'))
  check('git: starting one lists the files, without Orbis’s own', await until(async () => (await files()).includes('Home.md')) && existsSync(join(A, '.git')) && !(await files()).some((f) => f.startsWith('.orbis')))
  // Only for this repository: the person's name and signing are not for tests.
  for (const [k, v] of [['user.name', 'Test'], ['user.email', 'test@example.com'], ['commit.gpgsign', 'false'], ['core.autocrlf', 'false'], ['core.hooksPath', '.git/hooks']]) git('config', k, v)
  await click(message); await type('First version ✓'); await ready(); await click(commit)
  check('git: the first commit holds them all', await has('Nothing has changed') && git('log', '-1', '--format=%s').trim() === 'First version ✓' && git('status', '--porcelain') === '', git('status', '--porcelain'))
  const main = git('branch', '--show-current').trim()

  const odd = 'Daily/नोट #1 100% (é) & más.md'
  appendFileSync(join(A, 'Home.md'), '\nA new line for git.\n') // earlier parts leave no line end there
  appendFileSync(join(A, odd), 'more\r\n')
  writeFileSync(join(A, 'not this one.md'), 'x\n')
  check('git: changes made outside show up', await until(async () => (await files()).length === 3, 10000), (await files()).join())
  await click(`document.querySelector('.git li button[data-path="Home.md"]')`)
  check('git: side by side', await until(() => js(`return [...document.querySelectorAll('.diff .added')].some((c) => c.textContent === 'A new line for git.')`), 8000))
  await shot('git')
  await click(box('not this one.md')); await click(message); await type('Two of three'); await ready(); await click(commit)
  check('git: only the ticked files are committed', await has('Committed 2 files') && git('-c', 'core.quotePath=false', 'show', '--format=', '--name-only').trim().split('\n').sort().join() === [odd, 'Home.md'].sort().join() && git('status', '--porcelain').trim() === '?? "not this one.md"')

  await click(`document.querySelector('.git .branch')`); await click(btn('New branch')); await sleep(200)
  await type('an idea'); await click(btn('Make it')) // this tool's Enter sends no character, so it submits no form; ui-parts/git.mjs presses a real one
  check('git: a new branch', await has('Now on an-idea') && git('branch', '--show-current').trim() === 'an-idea', await js(`return document.querySelector('.git')?.innerText.slice(0, 200)`))
  appendFileSync(join(A, 'Home.md'), 'Only on the idea.\n')
  await until(async () => (await files()).includes('Home.md'), 10000)
  await click(message); await type('Idea'); await ready(); await click(commit); await has('Committed')
  await click(`document.querySelector('.git .branch')`); await click(btn(main, `document.querySelector('.git .menu')`))
  check('git: switching changes the files', await has(`Now on ${main}`) && !disk('Home.md').includes('Only on the idea.'), await js(`return document.querySelector('.git')?.innerText.slice(0, 200)`))
  await jump('Home'); await crumb('Home.md')
  check('git: and the app shows them so', await until(() => js(`const t = document.querySelector('.stage').innerText; return t.includes('A new line for git.') && !t.includes('Only on the idea.')`)))
  if (existsSync(join(A, 'not this one.md'))) unlinkSync(join(A, 'not this one.md'))
}
