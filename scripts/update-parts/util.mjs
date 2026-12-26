export const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
export async function until(f, ms = 10000) {
  for (const end = Date.now() + ms; ;) { try { const v = await f(); if (v) return v } catch {} if (Date.now() > end) return false; await sleep(100) }
}

/** Orbis windows of the program `ours` accepts, from `ps -axo pid=,command=`: not `orbis mcp`, not a web process. */
export const windows = (ps, ours) => ps.split('\n').map((l) => l.match(/^\s*(\d+)\s+(.*)$/)).filter((m) => m && / -root /.test(m[2]) && !/ mcp /.test(m[2]) && ours(+m[1], m[2])).map((m) => ({ id: +m[1], command: m[2] }))

/** The same file with one bit changed, in the middle. */
export function altered(file) { const b = Buffer.from(file); b[b.length >> 1] ^= 1; return b }

/** What this computer looks for in latest.json. */
export const PLATFORM = { win32: 'windows', darwin: 'darwin', linux: 'linux' }[process.platform] + '-' + { x64: 'x86_64', arm64: 'aarch64' }[process.arch]

// The page, for the two systems where it can be asked directly. `js` runs the body of a function there.
const button = (t) => `[...document.querySelectorAll('button')].find((b) => b.textContent.trim() === ${JSON.stringify(t)})`
export function page({ js, click, key, insert }) {
  const ui = {
    line: () => js(`const u = document.querySelector('.update'); return u ? u.innerText.replaceAll('\\n', ' ') : ''`),
    press: (t) => click(button(t)),
    async palette(words, label) {
      await key('k', 'mod')
      await until(() => js(`return !!document.querySelector('[role=combobox]')`)); await insert(words)
      if (!(await until(() => js(`const o = document.querySelector('[role=option]'); return !!o && o.textContent.includes(${JSON.stringify(label)})`)))) throw new Error(`the palette does not list ${label}`)
      await key('Enter')
    },
    async edit(line) { // the page that is open; `line` is in it
      await until(() => js(`return document.querySelector('.stage').innerText.includes(${JSON.stringify(line)})`))
      if (!(await js(`return !!document.querySelector('.cm-content')`))) await ui.press('Edit')
      await until(() => js(`return !!document.querySelector('.cm-content')`))
    },
    async typeAndPress(text, t) { await click(`document.querySelector('.cm-line:last-child')`); await insert(text); await ui.press(t) },
    async terminal(command) {
      await key('\`', 'ctrl')
      if (!(await until(() => js(`return !!document.activeElement && !!document.activeElement.closest('.xterm')`)))) throw new Error('no terminal')
      await insert(command); await key('Enter')
    },
    all: () => js(`return document.body.innerText`),
  }
  return ui
}
