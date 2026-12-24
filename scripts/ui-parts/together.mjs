// Split view and Git at once: what one side does to the other.
export default async ({ check, js, until, click, key, type, posOf, at, byText, button, menuItem, agentWrites, openItem, disk, row }) => {
  const A = 'notes/ada.md', B = 'notes/bo.md'
  const side = (path) => `[...document.querySelectorAll('.doc')].find((d) => d.querySelector('.crumb')?.dataset.path === ${JSON.stringify(path)})`
  const commits = () => js(`return window.__mock.git.commits.length`)
  const says = (t) => until(`document.querySelector('.git .told:not([data-old])')?.textContent.includes(${JSON.stringify(t)})`)
  await js(`window.__mock.trusted = true`)
  for (const [p, t] of [[A, 'Ada'], [B, 'Bo']]) await agentWrites(p, `---\ntitle: ${t}\n---\n# ${t}\n\n${t} line\n`)
  await openItem('Ada'); await openItem('Ada')
  await js(`const r = ${row('Bo')}; r.dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true }))`); await until(side(B))
  await click(await byText('.strip [role=tab]', 'Ada'), 'right'); await click(await menuItem('Open to the side'))
  await until(side(A)); await key('e', 2); await until(`${side(A)}.querySelector('.cm-content')`)
  await click(await posOf(`${side(B)}.querySelector('.crumb')`))
  await key('k', 2); await type('git changes'); await key('Enter')
  await click(await button('Start a repository here')); await until(`document.querySelector('.git li')`)

  await click(await at('.commit textarea')); await type('Both')
  await click(await posOf(`[...${side(A)}.querySelectorAll('.cm-line')].at(-1)`)); await key('End', 2); await type(' ONLY HERE')
  await js(`window.__mock.remove(${JSON.stringify(A)})`)
  for (const n of ['a commit', 'a second press']) {
    await click(await at('.commit textarea')); await key('Enter', 2)
    check(`${n} doesn’t go on without text that can’t be saved`, await says('couldn’t be saved') && (await commits()) === 0)
    await js(`document.querySelector('.git .told').dataset.old = 1`)
  }
  check('and the text is still there', await js(`return ${side(A)}.querySelector('.cm-content').textContent.includes('ONLY HERE')`))
  await js(`window.__mock.remove(${JSON.stringify(B)})`)
  check('Git stays open when the file under it goes', await until(`!document.querySelector('.strip')?.textContent.includes('Bo')`) && await js(`return !!document.querySelector('.git .commit') && document.querySelectorAll('.doc').length === 2`), String(await disk(B)))
}
