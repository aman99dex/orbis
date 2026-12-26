// Updates (lib/Update.svelte): offered, downloaded on a click, installed on another with the typed
// text saved, Later, off, offline, and a copy that can't update itself.
export default async ({ send, check, js, until, size, click, key, type, shot, at, button, openItem, load }) => {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
  const there = async (found, before = '') => {
    await js(`localStorage.removeItem('orbis-update-checked'); ${before}; localStorage.setItem('orbis-mock-update', ${JSON.stringify(JSON.stringify(found))})`)
    await load(); await sleep(300)
  }
  const bar = () => js(`return document.querySelector('.update [role=status]')?.textContent.trim() ?? ''`)
  const asked = (cmd) => js(`return (window.__updates ?? []).filter((u) => u.cmd === '${cmd}').length`)
  const palette = async (words) => { await key('k', 2); await type(words); await sleep(300); await key('Enter') }
  const listed = async () => {
    await key('k', 2); await type('for updates'); await sleep(300)
    const n = await js(`return [...document.querySelectorAll('[role=option]')].filter((o) => o.textContent.includes('for updates')).length`)
    await key('Escape')
    return n
  }

  const status = `document.querySelector('.update [role=status]')`
  const says = (words, ms) => until(`${status}?.textContent.includes(${JSON.stringify(words)})`, ms ?? 6000)
  const buttons = () => js(`return [...document.querySelectorAll('.update button')].map((b) => b.textContent).join()`)
  const restart = async () => { await click(await button('Download')); await click(await button('Restart to install')) }
  const installs = () => until(`(window.__updates ?? []).some((u) => u.cmd === 'install')`, 6000)

  check('without a key there is nothing about updates', (await bar()) === '' && (await listed()) === 0 && (await asked('check')) === 0)
  check('but the line a screen reader watches is there', await js(`return !!${status} && !document.querySelector('.update').offsetHeight`))

  await there({ version: '9.0.0' })
  check('a newer version is offered quietly', await says('Orbis 9.0.0 is available.'), await bar())
  check('nothing is fetched or installed without a click', (await asked('download')) === 0 && (await asked('install')) === 0)
  check('below the page, so nothing moves under the pointer', await js(`return document.querySelector('.update').getBoundingClientRect().top >= document.querySelector('.stage').getBoundingClientRect().bottom - 1`))
  await shot('update-ready')
  await load(); await sleep(400)
  check('it looks by itself only once a day', (await bar()) === '' && (await asked('check')) === 0)
  await palette('check for updates')
  check('the palette checks right away', await says('9.0.0 is available') && (await asked('check')) === 1)
  await click(await button('Later'))
  check('Later puts it away', (await bar()) === '' && (await asked('download')) === 0)
  await there({ version: '9.0.0' }, `localStorage.setItem('orbis-update-checked', String(Date.now() - 25 * 3600e3))`)
  check('and a day later it looks again', (await asked('check')) === 1 && (await bar()).includes('9.0.0'))

  // Two clicks: one fetches while work goes on, one restarts when the person is ready.
  await there({ version: '9.0.0' })
  await openItem('Note 7')
  if (!(await js(`return !!document.querySelector('.cm-content')`))) await click(await button('Edit'))
  await click(await at('.cm-line:last-child'))
  await click(await button('Download'))
  check('while it downloads, work goes on', (await bar()) === 'Downloading Orbis 9.0.0…' && (await js(`return document.querySelector('.update').textContent.includes('40%') && !document.querySelector('dialog[open]')`)), await bar())
  check('the editor has the keyboard back', await js(`return !!document.activeElement.closest('.cm-editor')`))
  await type('TYPED-WHILE-DOWNLOADING')
  check('downloaded, it waits to be asked', await says('Orbis 9.0.0 is downloaded.') && (await buttons()) === 'Restart to install,Later' && (await asked('install')) === 0, await bar())
  await shot('update-downloaded')
  await palette('check for updates')
  check('looking again keeps the download', await says('is downloaded') && (await asked('download')) === 1, await bar())
  await click(await at('.cm-line:last-child')); await type(' AND-JUST-BEFORE')
  await click(await button('Restart to install'))
  check('then it installs', await installs())
  check('with what was typed already on disk', await js(`const n = window.__updates.find((u) => u.cmd === 'install').files['notes/note-7.md']; return n.includes('TYPED-WHILE-DOWNLOADING') && n.includes('AND-JUST-BEFORE')`))
  check('and says it restarts', await js(`return document.querySelector('dialog[open] #update-title')?.textContent === 'Installing Orbis 9.0.0'`))
  await key('Escape'); await key('k', 2)
  check('nothing can be done meanwhile', await js(`return !!document.querySelector('dialog[open] #update-title') && !document.querySelector('[role=combobox]')`))
  await shot('update-installing')
  check('nor can the window be closed, which could leave half a program', (await js(`return await window.__canClose()`)) === false)

  // A program still running is warned about once, as on closing.
  await there({ version: '9.0.0' })
  const printed = (t) => until(`document.querySelector('.terminal .screen:not(.off) .xterm-rows')?.textContent.includes('${t}')`, 10000)
  await key('`', 2); await printed('mock>')
  await click(await at('.terminal .screen:not(.off)')); await type('serve'); await key('Enter')
  check('(a program is running in the terminal)', await printed('serving'))
  await restart()
  check('a running program stops the first restart', await until(`document.querySelector('.error')?.textContent.includes('Click Restart to install again')`, 6000) && (await asked('install')) === 0)
  await click(await button('Restart to install'))
  check('the second click goes ahead', await installs())

  // Windows: the installer closes other windows and agents' servers, so say so first.
  await there({ version: '9.0.0', others: 2 })
  await click(await button('Download'))
  await says('is downloaded')
  check('downloading warns of nothing', !(await bar()).includes('Another'))
  await click(await button('Restart to install'))
  check('others using Orbis are warned about first', await says('Another Orbis window or an agent') && (await asked('install')) === 0, await bar())
  await shot('update-others')
  await click(await button('Restart to install'))
  check('and the second click goes ahead', await installs())

  await there({ version: '9.0.0', refused: 'Windows refused to start the installer' })
  await restart()
  check('an installer that won’t start leaves a usable window', await says('Couldn’t install the update. Try again later.') && (await js(`return !document.querySelector('dialog[open]')`)), await bar())
  await key('k', 2)
  check('(the palette opens)', await js(`return !!document.querySelector('[role=combobox]')`))
  await key('Escape')

  check('and it closes again', (await js(`return await window.__canClose()`)) === true)

  await there({ version: '9.0.0', refused: 'Orbis was moved to /Users/a/Orbis (previous version).app. Move it back, or download Orbis again.' })
  await restart()
  check('an old app left elsewhere is named', await says('Orbis was moved to /Users/a/Orbis (previous version).app.'), await bar())

  await there({ version: '9.0.0', capture: true })
  await restart()
  check('an open quick capture is named', await says('Close quick capture, then try again.'), await bar())

  await there({ version: '9.0.0', broken: true })
  await click(await button('Download'))
  check('a file that fails its signature is not installed', await says('Orbis hasn’t changed') && (await buttons()) === 'Download,Later' && (await asked('install')) === 0, await bar())
  await click(await button('Later'))
  check('Later gives the page the keyboard back', await js(`return !!document.activeElement.closest('.stage')`))

  await there({ offline: true })
  check('offline, looking by itself says nothing', (await asked('check')) === 1 && (await bar()) === '' && !(await js(`return !!document.querySelector('.error')`)))
  const hours = await js(`return (Date.now() - Number(localStorage.getItem('orbis-update-checked'))) / 3600e3`)
  check('and it tries again in an hour, not a day', hours > 22.9 && hours < 23.1, String(hours))
  await load(); await sleep(300)
  check('but not before', (await asked('check')) === 0)
  await palette('check for updates')
  check('offline, asking says so', (await bar()) === 'Couldn’t check for updates. Check your internet connection, then try again.', await bar())
  await there({})
  await palette('check for updates')
  check('asking when current says so', (await bar()) === 'Orbis is up to date.', await bar())
  await click(await button('Dismiss'))
  check('Dismiss gives the page the keyboard back', await js(`return !!document.activeElement.closest('.stage')`))

  await palette('check for updates automatically')
  check('turning it off is answered', (await bar()) === 'Orbis won’t check for updates by itself.', await bar())
  await there({ version: '9.0.0' })
  check('turned off, it does not look by itself', (await asked('check')) === 0 && (await bar()) === '')
  await palette('check for updates')
  check('but still when asked', await says('9.0.0'))
  await palette('check for updates automatically')
  check('turning it on is answered', (await bar()) === 'Orbis will check once a day.', await bar())
  await there({ version: '9.0.0' })
  check('and it looks again', (await asked('check')) === 1)

  // So is a commit, which is then stopped first: cut off, it would leave the repository locked.
  await there({ version: '9.0.0' })
  await js(`window.__mock.trusted = true`); await palette('git changes'); await click(await button('Start a repository here'))
  await until(`document.querySelector('.git li')`); await js(`window.__mock.git.wait = 60000`)
  await click(await at('.commit textarea')); await type('Slow'); await key('Enter', 2)
  await restart()
  check('a commit going on stops the first restart', await until(`document.querySelector('.error')?.textContent.startsWith('Git is still running. Click Restart')`) && (await asked('install')) === 0)
  await click(await button('Restart to install'))
  check('the second stops the commit, then installs', await installs() && (await js(`return window.__mock.git.calls.includes('stop') && !window.__mock.git.commits.length`)))

  await there({ version: '9.0.0', blocked: 'The .deb package can’t update itself.' })
  check('a copy that can’t update itself says so', (await bar()) === 'Orbis 9.0.0 is available. The .deb package can’t update itself.', await bar())
  check('and offers the download page, nothing to download here', (await buttons()) === 'Download page,Later')
  for (const theme of ['light', 'dark']) {
    await there({ version: '9.0.0', blocked: 'Orbis can’t replace itself where it is. Move it to a folder you can write to.' }, `localStorage.setItem('orbis-theme', '${theme}')`)
    await shot(`update-blocked-${theme}`)
  }
  await size(720, 480); await sleep(300)
  check('720x480: the notice fits', await js(`return document.documentElement.scrollWidth <= 720 && [...document.querySelectorAll('.update button')].every((b) => b.getBoundingClientRect().right <= 720 && b.getBoundingClientRect().bottom <= 480)`))
  await shot('update-small')
}
