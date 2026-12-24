// Code files: they open in the editor, in colour, and can be made, typed in and renamed.
export default async ({ check, js, until, click, key, type, shot, button, menuItem, at, crumb, disk, agentWrites, openItem, posOf, wheel }) => {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
  const colours = () => js(`return new Set([...document.querySelectorAll('.cm-line span')].map((s) => getComputedStyle(s).color)).size`)
  const files = {
    'src/app.py': 'import os\n\nclass Tank:\n    """Holds water."""\n    def __init__(self, litres: int = 1000):\n        self.litres = litres  # full\n\nprint(Tank(24).litres, "ok", True)\n',
    'src/main.rs': 'use std::fs;\n\n/// Reads it.\nfn main() -> Result<(), std::io::Error> {\n    let n: usize = 42;\n    println!("{n}");\n    Ok(())\n}\n',
    'src/App.java': 'public class App {\n  // start\n  public static void main(String[] args) { int x = 1; System.out.println("hi"); }\n}\n',
    'src/app.ts': 'type A = { b: number }\nexport const f = async (a: A) => `x${a.b}` // note\n',
    'src/App.svelte': '<script lang="ts">\n  let n = 1\n</script>\n<p class="a">{n}</p>\n',
    'src/run.bat': '@echo off\necho Don\'t ' + 'C:\\a'.repeat(60) + '\nrem hello\nset NAME="x"\nif exist a.txt echo %NAME% 12\n',
    'src/Makefile': '# build\nall: main.o\n\tcc -o "app" main.o\n',
    'src/build.zig': 'const std = @import("std");\npub fn main() void { return; } // 1\n',
    'src/Dockerfile': 'FROM rust:1\n# copy\nCOPY . /app\nRUN cargo build --release\n',
    'src/data.json': '{ "a": [1, true, null, "x"] }\n',
    'src/style.css': '.a { color: #fff; margin: 4px } /* c */\n',
    'src/query.sql': "SELECT id, name FROM t WHERE n > 3 -- all\n  AND name = 'x';\n",
  }
  for (const [p, c] of Object.entries(files)) await agentWrites(p, c)
  await sleep(600)
  const dull = []
  for (const p of Object.keys(files)) {
    await openItem(p.split('/').pop())
    if (!(await until(`document.querySelector('.crumb').dataset.path === '${p}' && new Set([...document.querySelectorAll('.cm-line span')].map((s) => getComputedStyle(s).color)).size >= 2`, 8000))) dull.push(`${p}: ${await colours()} colours`)
  }
  check('every kind of code opens in the editor, in colour', !dull.length, dull.join(', '))
  await openItem('app.py'); await until(`document.querySelectorAll('.cm-line span').length > 8`)
  check('code needs no Edit button, and names its language', !(await js(`return [...document.querySelectorAll('.tools button')].some((b) => /^(Edit|Read)$/.test(b.textContent))`)) && (await js(`return document.querySelector('.wrap .status').textContent`)).startsWith('Python'), await js(`return document.querySelector('.wrap .status').textContent`))
  await shot('code-light')

  await click(await posOf(`[...document.querySelectorAll('.cm-line')].find((l) => l.textContent.includes('self.litres ='))`)); await key('End'); await key('Enter')
  await type('self.name = "tank"')
  check('a new line keeps the indentation, and typing saves', await until(`window.__mock.read('src/app.py').includes('# full\\n        self.name = "tank"\\n')`), await disk('src/app.py'))
  await key('Tab')
  check('Tab indents instead of leaving the editor', await js(`return document.activeElement.classList.contains('cm-content')`))
  await key('z', 2)

  // Making one by name, in the folder that is selected.
  await click(await at('.new')); await click(await menuItem('Code file'))
  await until(`document.activeElement?.matches('.tree input')`); await type('hello.go'); await key('Enter')
  check('New > Code file makes it by name and opens it', await until(`document.querySelector('.crumb')?.dataset.path.endsWith('hello.go') && document.activeElement.classList.contains('cm-content')`), await crumb())
  const made = await crumb()
  await type('package main\n\nfunc main() {}\n')
  check('what is typed there is saved', await until(`window.__mock.read(${JSON.stringify(made)})?.includes('func main')`))

  await click(await posOf(`[...document.querySelectorAll('.tree .row')].find((r) => r.querySelector('.name')?.textContent === 'hello.go')`)); await key('F2')
  await until(`document.activeElement?.matches('.tree input')`); await type('server')
  await key('Enter')
  check('renaming keeps the ending', await until(`document.querySelector('.crumb')?.dataset.path.endsWith('server.go')`) && !!(await disk(made.replace('hello', 'server'))), await crumb())
  await click(await posOf(`[...document.querySelectorAll('.tree .row')].find((r) => r.querySelector('.name')?.textContent === 'server.go')`)); await key('F2')
  await until(`document.activeElement?.matches('.tree input')`); await key('a', 2); await type('server.rs'); await key('Enter')
  check('unless another is typed', await until(`document.querySelector('.crumb')?.dataset.path.endsWith('server.rs')`) && await until(`document.querySelector('.wrap .status')?.textContent.startsWith('Rust')`), await crumb())

  // Very wide lines scroll sideways, and long files scroll down.
  await agentWrites('src/long.js', `const wide = "${'x'.repeat(4000)}"\n` + Array.from({ length: 400 }, (_, i) => `let a${i} = ${i}`).join('\n')); await sleep(500)
  await openItem('long.js'); await sleep(400)
  const [x, y] = await at('.cm-scroller'); await wheel(x, y, 1500, 8)
  check('long and wide code scrolls', await js(`const s = document.querySelector('.cm-scroller'); return s.scrollTop > 1000 && s.scrollWidth > s.clientWidth * 2`))

  await agentWrites('notes/with-code.md', '# With code\n\n```python\ndef f(x: int):\n    return "a" + str(1)  # yes\n```\n'); await sleep(500)
  await openItem('With code')
  check('code inside a note is in colour too', await until(`new Set([...document.querySelectorAll('.prose pre code span')].map((s) => getComputedStyle(s).color)).size >= 3`, 8000))
  await openItem('main.rs'); await js(`document.documentElement.dataset.theme = 'dark'`); await sleep(600); await shot('code-dark')
  await js(`document.documentElement.dataset.theme = 'light'`)
}
