// Run code in the real app: real python and node, a code block with its output kept, and a
// language that isn't installed. Everything is written into the temporary folder.
import { execFileSync } from 'node:child_process'
import { existsSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

export default async ({ A, sleep, check, until, js, shot, click, btn, jump, crumb, disk, says, screen }) => {
  // Later parts find the app as this one did: no dialog, no tabs of ours, no terminal holding the keys.
  const tabs = () => js(`return document.querySelectorAll('.terminal [role=tab]').length`)
  const before = await tabs()
  let changed = ''
  const leave = async () => {
    await js(`for (const d of document.querySelectorAll('dialog[open]')) d.close()`)
    if (changed) await js(`await window.__TAURI_INTERNALS__.invoke('set_run_command', { ending: ${JSON.stringify(changed)}, command: '' })`)
    for (let i = await tabs(); i > before; i--) {
      await click(`[...document.querySelectorAll('.terminal .tab')].at(-1).querySelector('.x')`)
      await until(async () => (await tabs()) < i)
    }
    if (await js(`return !!document.querySelector('.terminal')?.offsetHeight`)) await click(`document.querySelector('.terminal [aria-label="Hide the terminal"]')`)
    await js(`document.activeElement?.blur()`)
  }
  try {
    writeFileSync(join(A, 'Projects/run me.py'), 'import os\nprint("PY-" + str(6 * 7), "IN", os.path.basename(os.getcwd()))\n')
    writeFileSync(join(A, 'Projects/go.js'), 'console.log("JS-" + 6 * 7)\n')
    writeFileSync(join(A, 'Blocks.md'), '# Blocks\n\n```python\nimport os\nprint("BLOCK-" + str(6 * 7), os.path.basename(os.getcwd()))\n```\n\nafter\n')
    await sleep(1500)

    const open = async (name, path) => {
      await js(`document.activeElement?.blur()`) // a shell that has the keyboard keeps Ctrl+K
      await jump(name)
      if (!(await crumb(path))) throw new Error(`${path} did not open`)
    }
    const runButton = `document.querySelector('.tools .run > button')`
    const dialog = () => js(`return document.querySelector('dialog.run-dialog[open]')?.innerText ?? ''`)
    const trustIfAsked = async () => {
      const asked = await until(() => js(`return !!document.querySelector('dialog[open] #trust-title')`), 1500)
      if (!asked) return
      await until(() => js(`return !document.querySelector('dialog[open] button:disabled')`))
      await click(btn('Yes, I trust it'))
    }

    await open('run me', 'Projects/run me.py')
    check('opening a script runs nothing', !(await says('PY-42', 1500)))
    await click(runButton); await trustIfAsked()
    check('Run runs real python, in the folder', await says('PY-42 IN My Vault', 30000), (await screen()).slice(-300))
    await shot('run-python')

    await open('go.js', 'Projects/go.js')
    await click(runButton); await trustIfAsked()
    check('and real node', await says('JS-42', 30000), (await screen()).slice(-300))

    await open('Blocks', 'Blocks.md')
    if (await js(`return !!document.querySelector('.cm-content')`)) await click(btn('Read'))
    await click(`document.querySelector('.prose .run-block button')`); await trustIfAsked()
    check('a code block runs with the folder as working directory', await says('BLOCK-42 My Vault', 30000), (await screen()).slice(-300))
    check('its file is not in the folder', !existsSync(join(A, 'snippet.py')) && !disk('Blocks.md').includes('```output'))
    await click(`document.querySelector('.prose .run-block button:nth-child(2):not([hidden])')`)
    check('Keep output writes it under the block on disk', await until(() => disk('Blocks.md').includes('```\n```output\nBLOCK-42 My Vault\n```\n\nafter\n')), JSON.stringify(disk('Blocks.md')))
    await shot('run-block')

    const missing = [['julia', 'jl', 'Julia'], ['Rscript', 'r', 'R'], ['dart', 'dart', 'Dart'], ['lua', 'lua', 'Lua'], ['ruby', 'rb', 'Ruby']]
      .find(([program]) => { try { execFileSync('where', [program], { stdio: 'ignore' }); return false } catch { return true } })
    if (!missing) { check('a missing language is named', true, 'skipped: everything is installed here'); return }
    const [, ending, name] = missing
    changed = ending
    writeFileSync(join(A, `Projects/absent.${ending}`), 'x\n')
    await sleep(1500)
    await open(`absent.${ending}`, `Projects/absent.${ending}`)
    await click(runButton)
    check('a language that isn’t installed is named', await until(async () => (await dialog()).includes(`${name} isn’t installed`)), await dialog())
    await shot('run-missing')

    // The folder's own command is kept with the app's settings, not in the folder.
    await click(btn('Change command…', `document.querySelector('dialog.run-dialog')`))
    await until(() => js(`return !!document.querySelector('dialog.run-dialog[open] input')`))
    await js(`const i = document.querySelector('dialog.run-dialog[open] input'); i.value = 'python {file}'; i.dispatchEvent(new Event('input', { bubbles: true }))`)
    await click(btn('Save', `document.querySelector('dialog.run-dialog[open]')`))
    await until(async () => !(await dialog()))
    writeFileSync(join(A, `Projects/absent.${ending}`), 'print("OWN-" + str(6 * 7))\n')
    await sleep(1500)
    await click(runButton); await trustIfAsked()
    check('a changed command is what runs', await says('OWN-42', 30000), (await screen()).slice(-300))
    check('and nothing about it is written into the folder', !existsSync(join(A, '.orbis/run.json')) && !existsSync(join(A, 'run.json')))
  } finally { await leave() }
}
