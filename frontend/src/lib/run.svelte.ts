// Running code: the Run button and the palette for a file, and the buttons under a note's code blocks.
// Everything here starts from a click; nothing may call it because something was opened.
import { mount, unmount, type ComponentProps } from 'svelte'
import * as api from './api'
import type { Command } from './Palette.svelte'
import RunDialog from './RunDialog.svelte'
import { run, typed, type Ended } from './jobs'
import { blockEnding, cargoArgs, endingOf, fill, kindOf, misread, words, type Block } from './runPlan'

/** Whether an open file gets a Run button. */
export const runnable = (doc: api.Doc | null): doc is api.Doc => !!doc?.text && !!kindOf(endingOf(doc.card.path))
const nameOf = (path: string) => path.slice(path.lastIndexOf('/') + 1)
/** The commands this folder runs files with instead of the usual ones, by ending. */
const own = () => api.call<Record<string, string>>('run_commands')

function dialog(props: Omit<ComponentProps<typeof RunDialog>, 'onclose'>) {
  const shown = mount(RunDialog, { target: document.body, props: { ...props, onclose: () => void unmount(shown) } })
}
const say = (title: string, message: string, ending?: string) =>
  dialog({ title, message, change: ending ? () => void changeCommand(ending) : undefined })

export async function changeCommand(ending: string) {
  try {
    const kind = kindOf(ending)!
    const mine = (await own())[ending] ?? ''
    dialog({
      title: `Run command for .${ending} files`,
      command: mine || kind.tries[0],
      custom: !!mine,
      save: (command: string) => api.call<null>('set_run_command', { ending, command: command === kind.tries[0] ? '' : command }),
    })
  } catch (e) { say('Couldn’t read the run command', String(e)) }
}

/** Runs `file` (or the block written to a file of its own) with the command for `ending`. */
async function start(ending: string, file: string | (() => Promise<string>), title: string, slot: string, path: string): Promise<Ended | null> {
  try {
    const kind = kindOf(ending)!
    const mine = words((await own())[ending] ?? '')
    let tries = mine.length ? [mine] : kind.tries.map(words)
    if (!mine.length && ending === 'rs') {
      const where = cargoArgs(path, (await api.cards()).map((c) => c.path))
      if (!where) { say('Not a Cargo project', `${nameOf(path)} can’t be run on its own: there is no Cargo.toml in its folder or above it.`, ending); return null }
      tries = [['cargo', 'run', ...where]]
    }
    const names = [...new Set(tries.map((t) => t[0]))]
    const have = await api.programs(names)
    const found = tries.find((t) => have.includes(t[0]))
    if (!found) {
      if (mine.length) say(`${names[0]} isn’t installed`, `This folder runs .${ending} files with “${typed(mine)}”, and ${names[0]} wasn’t found on this computer.`, ending)
      else say(`${kind.name} isn’t installed`, `Running .${ending} files needs ${kind.name}, and Orbis didn't find it on this computer. Install ${kind.name}, restart Orbis, then press Run again.`, ending)
      return null
    }
    // A block's file is written with the mark; the person's own file is left as it is.
    // ponytail: reads the saved file, so text typed within the autosave delay isn't looked at
    if (typeof file === 'string' && misread(found[0], (await api.openDoc(path)).content)) {
      say('PowerShell would misread this file', `${nameOf(path)} has characters such as dashes or accents and no byte-order mark, so Windows PowerShell could run something other than what you see. Save it as “UTF-8 with BOM”, or install PowerShell 7 (pwsh).`, ending)
      return null
    }
    // A block's file is written first, so the trust question can show the whole command.
    const at = typeof file === 'string' ? file : await file()
    return await run({ words: fill(found, at), title, slot })
  } catch (e) { say('Couldn’t run it', String(e)) }
  return null
}

export const runFile = (path: string) => start(endingOf(path), `./${path}`, nameOf(path), `run:${path}`, path)

export const runActions = (doc: api.Doc | null): Command[] => !runnable(doc) ? [] : [
  { label: `Run ${nameOf(doc.card.path)}`, icon: 'run', words: 'execute code script', run: () => void runFile(doc.card.path) },
  { label: 'Change the Run command', icon: 'run', words: 'execute code settings', run: () => void changeCommand(endingOf(doc.card.path)) },
]

// What the last run of a block printed, until it is kept or the app reloads.
const offers = new Map<string, string>()
/** Runs still going, with the path their note has now. */
const going = new Set<{ path: string }>()
export function followRuns(next: (path: string) => string) {
  for (const g of going) g.path = next(g.path)
  for (const [key, text] of [...offers]) {
    const [path, ...rest] = JSON.parse(key)
    offers.delete(key)
    offers.set(JSON.stringify([next(path), ...rest]), text)
  }
}
const keyOf = (path: string, b: Block) => JSON.stringify([path, b.lang, b.code, b.nth])

export type BlockButtons = HTMLSpanElement & { refresh: () => void; focusIf: (key: string) => boolean }
/** Run, and after a run "Keep output", for one code block. `block` says which it is now (null: gone);
 *  `keep` writes the output into the note and throws if it can't. Call `refresh` once it is on the page. */
export function blockButtons(path: string, block: () => Block | null, keep: (b: Block, output: string) => Promise<unknown>) {
  const el = document.createElement('span') as BlockButtons
  el.className = 'run-block'
  const button = (text: string, label: string, act: () => unknown) => {
    const b = el.appendChild(document.createElement('button'))
    b.type = 'button'
    b.textContent = text
    b.title = label
    b.addEventListener('mousedown', (e) => e.preventDefault()) // the editor keeps its cursor
    b.addEventListener('click', (e) => { e.preventDefault(); e.stopPropagation(); act() })
    return b
  }
  const runs = button('Run', 'Run this code block', async () => {
    const b = block(), ending = b && blockEnding(b.lang)
    if (!b || !ending) return
    offers.delete(keyOf(path, b))
    refreshAll()
    const file = () => api.call<string>('run_snippet', { ending, code: b.code })
    const note = { path }
    going.add(note)
    const ended = await start(ending, file, `${nameOf(path)} (block)`, `run:${path}`, path)
    going.delete(note)
    if (ended?.text) offers.set(keyOf(note.path, b), ended.text)
    refreshAll()
    // The run took the keyboard to its terminal: bring it back to the block, if it is still there.
    if (ended && document.activeElement?.closest('.terminal')) {
      for (const e of document.querySelectorAll<BlockButtons>('.run-block')) if (e.focusIf?.(keyOf(note.path, b))) break
    }
  })
  const kept = button('Keep output', 'Write this output under the block, replacing any output already there', async () => {
    const b = block(), output = b && offers.get(keyOf(path, b))
    if (!b || output === undefined || output === null) return
    try {
      await keep(b, output)
      offers.delete(keyOf(path, b))
      refreshAll()
    } catch (e) { say('Couldn’t keep the output', String(e)) }
  })
  kept.hidden = true
  el.refresh = () => {
    const b = block()
    kept.hidden = !b || !offers.has(keyOf(path, b))
    if (!b) return
    // Which block is which, for someone who hears the buttons and doesn't see where they are.
    const which = `${kindOf(blockEnding(b.lang)!)!.name} block ${b.no}`
    runs.setAttribute('aria-label', `Run ${which}`)
    kept.setAttribute('aria-label', `Keep output of ${which}`)
  }
  el.focusIf = (key) => {
    const b = block()
    if (!b || keyOf(path, b) !== key) return false
    ;(kept.hidden ? runs : kept).focus()
    return true
  }
  return el
}
/** The page may have drawn a block again while it ran, so every button looks for itself. */
const refreshAll = () => { for (const e of document.querySelectorAll<BlockButtons>('.run-block')) e.refresh?.() }
