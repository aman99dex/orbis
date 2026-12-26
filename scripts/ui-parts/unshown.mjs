// Files Orbis can't show as text: each says the true reason and what to do, wherever it comes up.
export default async ({ check, js, until, click, key, shot, menuItem, posOf, crumb, openItem }) => {
  const rowAt = (name) => posOf(`[...document.querySelectorAll('.tree .row')].find(r => r.querySelector('.name')?.textContent === ${JSON.stringify(name)})`)
  const theme = (t) => js(`document.documentElement.dataset.theme = ${JSON.stringify(t)}`)
  const said = (sel) => js(`return document.querySelector(${JSON.stringify(sel)})?.innerText.replace(/\\n+/g, ' / ') ?? ''`)
  // The mock's characters stand for bytes; \ufffd is one that isn't UTF-8.
  await js(`const w = (p, s) => window.__mock.write('odd/' + p, s), big = 'x'.repeat((8 << 20) + 1)
    w('big.txt', big); w('big.rs', big); w('notepad.txt', '\\xff\\xfeh\\0i\\0'); w('notepad.ini', '\\xff\\xfea\\0'); w('western.txt', 'caf\\ufffd'); w('western.py', 'caf\\ufffd')
    w('picture.txt', '\\x89PNG\\0\\0'); w('stuff.zip', 'PK\\0'); w('fine.txt', 'plain words')`)
  for (const [name, reason, todo] of [
    ['big.txt', 'over 8 MB', 'split it'], ['big.rs', 'over 8 MB', 'split it'],
    ['notepad.txt', 'UTF-16', 'encoding UTF-8'], ['notepad.ini', 'UTF-16', 'encoding UTF-8'],
    ['western.txt', 'isn’t saved as UTF-8', 'encoding UTF-8'], ['western.py', 'isn’t saved as UTF-8', 'encoding UTF-8'],
    ['picture.txt', 'isn’t text', 'the app you normally use'], ['stuff.zip', 'isn’t text', 'the app you normally use'],
  ]) {
    await openItem(name)
    await until(`document.querySelector('.other .path')?.textContent === 'odd/${name}'`)
    const text = await said('.other')
    check(`${name} says why it can’t be shown, and what to do`, text.includes(reason) && text.includes(todo) && /large|over/.test(text) === name.startsWith('big'), text)
  }
  await openItem('fine.txt')
  check('and text that is fine is shown', await until(`document.querySelector('.stage')?.innerText.includes('plain words')`), await crumb())

  await openItem('notepad.txt')
  await theme('light'); await shot('unshown-light'); await theme('dark'); await shot('unshown-dark'); await theme('light')
  await click(await rowAt('notepad.txt'), 'right'); await until(`document.querySelector('.menu.float')`); await click(await menuItem('Duplicate'))
  await until(`document.querySelector('.error')`)
  check('Duplicate says the same reason', (await said('.error')).includes('UTF-16') && !(await said('.error')).includes('large'), await said('.error'))
  await shot('unshown-duplicate')

  await openItem('fine.txt')
  await js(`window.__mock.write('templates/daily.md', 'caf\\ufffd {{date}}')`)
  await until(`[...document.querySelectorAll('.tree .row .name')].some(n => n.textContent === 'templates')`) // the page has heard of it
  await key('d', 2)
  check('today’s note is not made empty from a template that can’t be read', await until(`document.querySelector('.error')?.innerText.includes('templates/daily.md')`)
    && !(await js(`try { return window.__mock.read('notes/daily/' + new Date().toLocaleDateString('sv') + '.md') != null } catch { return false }`)), `${await said('.error')} | ${await crumb()}`)
}
