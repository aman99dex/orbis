// The three styles, picked with real clicks, each in light and dark.
export default async ({ check, js, until, click, shot, at, button, key, openItem, load }) => {
  await js(`window.__mock.write('notes/plan.md', ${JSON.stringify('---\ntitle: Launch plan\n---\n# Launch plan\n\nOrders must add up before we ship. See [the architecture](../pages/architecture.html).\n\n## Before launch\n\n- [x] Write the test\n- [ ] Ship on Friday\n\n| Part | Owner | Ready |\n| --- | --- | --- |\n| Installers | Sam | Yes |\n\n```js\nconst total = lines.reduce((a, b) => a + b, 0) // cents\n```\n')})
    window.__mock.write('src/orders.ts', ${JSON.stringify("import { load } from './db'\n\n/** What an order costs, in cents. */\nexport async function total(id: string): Promise<number> {\n  const order = await load(id)\n  if (!order) throw new Error(`no order ${id}`)\n  return order.lines.map((l) => l.price * l.qty).reduce((a, b) => a + b, 0)\n}\n\nexport class Cart {\n  private items = new Map<string, number>()\n  add(sku: string, n = 1) { this.items.set(sku, (this.items.get(sku) ?? 0) + n) }\n}\n")})`)
  check('a long folder name stays on one line', await js(`const b = document.querySelector('.folder'), t = b.querySelector('span').firstChild, was = t.data, h = b.offsetHeight
    t.data = 'Field notes from the garden'; const same = b.offsetHeight === h; t.data = was; return same`))
  const looks = [['Orbit', 'orbit', 'Figtree'], ['Harbor', 'harbor', 'Instrument'], ['Daylight', 'daylight', 'Hanken']], seen = new Set()
  for (const [label, name, font] of looks) for (const mode of ['Light', 'Dark']) {
    await click(await at('.gear'))
    await click(await button(label)); await click(await button(mode))
    check(`${label} ${mode}: the menu stays open to try another`, await js(`return !!document.querySelector('.looks')`))
    if (mode === 'Dark') await shot(`styles-menu-${name}`)
    await key('Escape')
    check(`${label}: its own font is really loaded`, await until(`[...document.fonts].some((f) => f.family.includes('${font}') && f.status === 'loaded') && getComputedStyle(document.body).fontFamily.includes('${font}')`))
    seen.add(await js(`return getComputedStyle(document.querySelector('.app')).backgroundColor`))
    const low = await js(`
      const lum = (c) => { const [r, g, b] = c.match(/[\\d.]+/g).map(Number).map(v => { v /= 255; return v <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4 }); return .2126 * r + .7152 * g + .0722 * b }
      const probe = document.body.appendChild(document.createElement('i')), bad = []
      const rgb = (v) => { probe.style.color = 'var(' + v + ')'; return getComputedStyle(probe).color }
      const code = ['word', 'text', 'value', 'call', 'type', 'name'].map((n) => ['--code-' + n, ['--sheet', '--sheet-2', '--term']])
      for (const [fg, bgs] of [['--ink', ['--sheet', '--sheet-2', '--chrome', '--chrome-2', '--chrome-3']], ['--ink-2', ['--sheet', '--sheet-2', '--chrome', '--chrome-3']], ['--ink-3', ['--sheet', '--chrome', '--term']], ['--agent', ['--sheet', '--agent-soft', '--sheet-2']], ['--btn-ink', ['--btn']], ['--danger', ['--sheet', '--term']], ...code])
        for (const bg of bgs) { const a = lum(rgb(fg)), b = lum(rgb(bg)), r = (Math.max(a, b) + .05) / (Math.min(a, b) + .05); if (r < 4.5) bad.push(fg + ' on ' + bg + ' ' + r.toFixed(2)) }
      probe.remove(); return bad.join(', ')`)
    check(`${label} ${mode}: text contrast is at least 4.5:1`, !low, low)
    await openItem('Launch plan'); await until(`document.querySelector('.prose table')`); await shot(`styles-${name}-${mode}-note`)
    await openItem('orders.ts'); await until(`document.querySelector('.cm-content')?.textContent.includes('Cart')`); await shot(`styles-${name}-${mode}-code`)
  }
  check('six different looks', seen.size === 6, [...seen].join(' '))
  await load()
  check('the style is remembered', await until(`document.documentElement.dataset.look === 'daylight' && document.documentElement.dataset.theme === 'dark'`))
}
