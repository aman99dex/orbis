// Starting a program (lib/jobs.ts): the trust question, the terminal tab it gets, and how it ends.
export default async ({ check, js, until, click, key, shot, at, button, load }) => {
  const start = (job) => js(`const { run } = await import('/src/lib/jobs.ts'); window.__got = 'waiting'; run(${JSON.stringify(job)}).then((r) => (window.__got = r)); return 1`)
  const got = () => js(`return window.__got`)
  const ran = () => js(`return window.__mock.ran.length`)
  const asking = `document.querySelector('dialog[open] #trust-title')`
  const tabs = () => js(`return [...document.querySelectorAll('.terminal [role=tab]')].map((t) => t.textContent).join()`)

  await start({ words: ['python', './a b.py'], title: 'a b.py', slot: 'x' })
  check('the first program in a folder asks for trust', await until(asking) && (await ran()) === 0)
  await shot('trust')
  check('and "no" has the keyboard', await js(`return document.activeElement?.textContent.startsWith('No')`))
  await key('Escape')
  check('Escape is a no: nothing runs, and no terminal opens', await until(`window.__got === null`) && (await ran()) === 0 && !(await js(`return !!document.querySelector('.terminal')?.offsetHeight`)))

  await start({ words: ['python', './a b.py'], title: 'a b.py', slot: 'x', env: { A: '1' } })
  await until(asking); await click(await button('Yes, I trust it'))
  check('yes runs it, its words as they are', await until(`window.__got?.code === 0`, 10000) && JSON.stringify(await js(`return window.__mock.ran`)) === '[{"words":["python","./a b.py"],"env":{"A":"1"}}]', JSON.stringify(await got()))
  check('and gives back what it printed', (await got()).text === 'ran python ./a b.py', JSON.stringify(await got()))
  check('the tab says so and shows what ran', (await tabs()) === 'a b.py (done)' && (await js(`return document.querySelector('.terminal .ran').textContent`)) === 'python ./a b.py')

  await start({ words: ['python', 'fail.py'], title: 'fail.py', slot: 'x' })
  check('the next in its slot takes the same tab, and is not asked about', await until(`window.__got?.code === 1`) && (await tabs()) === 'fail.py (ended)')
  await start({ words: ['node', 'serve.js'], title: 'serve.js', slot: 'x' })
  await until(`document.querySelector('.terminal [role=tab]')?.textContent === 'serve.js' && window.__mock.ran.length === 3`)
  await start({ words: ['node', 'serve.js'], title: 'serve.js', slot: 'x' })
  check('one still running is not started twice', await until(`document.querySelector('.terminal [role=alert]')?.textContent.includes('still running')`) && (await got()) === null && (await ran()) === 3)
  await shot('jobs')
  await click(await at('.terminal .screen:not(.off)')); await key('c', 2)
  check('Ctrl+C stops it', await until(`document.querySelector('.terminal [role=tab]')?.textContent === 'serve.js (ended)'`))
  await start({ words: ['cobol', 'x'], title: 'x' })
  check('a program that is missing is named', await until(`document.querySelector('.error')?.textContent.includes("cobol isn't installed")`) && (await got()) === null && (await tabs()) === 'serve.js (ended)')
  await load()
  check('nothing runs after a restart by itself', (await ran()) === 0 && !(await js(`return !!document.querySelector('.terminal')`)))
}
