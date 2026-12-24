// The chat in the agent panel. It outlives the panel, which can be hidden while Claude works.
// Rust does the deciding (src-tauri/src/acp.rs): from here goes a question's number and yes or no.
import { Channel, isTauri } from '@tauri-apps/api/core'
import { diffRows, visible, type Row } from './acpText'
import { call } from './api'
import { run, trust } from './jobs'

/** The version Rust accepts; a test there reads this line. */
export const HELPER = ['npm', 'install', '-g', '--omit=optional', '@agentclientprotocol/claude-agent-acp@0.119.2']

export type Change = {
  /** `key` is this card's own; another chat's question may have the same id. */
  kind: 'change'; key: number; id: number; path: string; made: boolean; rows: Row[]; added: number; removed: number
  /** "Always" was on when it was asked. */
  auto: boolean
  /** The file has the bar with Keep and Undo. */
  undo: boolean
  how: 'open' | 'sent' | 'written' | 'differs' | 'failed' | 'rejected' | 'withdrawn' | 'stale'
  /** Just shown: a click or key meant for what was there before must not land on Accept. */
  soon: boolean
  problem: string
  /** The file's line ends change as well. */
  ends: boolean
  /** "Stop asking" is ticked. */
  always: boolean
}
export type Item = { kind: 'you' | 'claude' | 'note'; text: string } | Change
type Said =
  | { kind: 'text' | 'doing' | 'note'; text: string }
  | { kind: 'ask'; id: number; old: number | null; path: string; before: string | null; after: string; ends: boolean; auto: boolean }
  | { kind: 'settled'; id: number; how: Change['how']; undo: boolean }
  | { kind: 'turn'; why: string; signin: boolean }
  | { kind: 'end'; why: string }

type Need = null | 'claude' | 'helper' | 'signin'
/** The first sentence of each box about it. */
export const FIRST = {
  claude: 'This panel uses the Claude Code on your computer, and it isn’t installed yet.',
  helper: 'Orbis needs version 0.119.2 of a free helper to talk to your Claude Code.',
  signin: 'Claude Code isn’t signed in.',
}

export const chat = $state({
  now: 'off' as 'off' | 'starting' | 'ready' | 'working' | 'stopping',
  /** What the person has to do first. */
  need: null as Need,
  /** "Check again" found nothing new. */
  still: false,
  items: [] as Item[],
  draft: '',
  doing: '',
  /** Changes in this folder are accepted without asking. */
  always: false,
  /** For a screen reader. */
  said: '',
})
export const working = () => chat.now === 'starting' || chat.now === 'working' || chat.now === 'stopping'
export const waiting = () => chat.items.some((i) => i.kind === 'change' && i.how === 'open')

/** Saves what is typed in the editor; false if it couldn't. App.svelte's. */
let save: () => Promise<boolean> = async () => true
export const saveWith = (f: typeof save) => (save = f)

// What an ended chat still says is dropped.
let round = 0, sent = '', heard = ''

/** Said again if it is the same as before: a screen reader hears only what is new. */
const tell = (text: string) => (chat.said = text === chat.said ? `${text}\u00A0` : text)
function needs(need: Need) {
  chat.need = need; chat.still = false
  if (need) tell(FIRST[need])
}

/** `again`: the person asked for another look. */
export async function check(again = false) {
  chat.always = await call<boolean>('acp_always', { on: null }).catch(() => false)
  if (chat.now !== 'off') return
  const was = chat.need, need = await call<Need>('acp_need')
  if (need || was !== 'signin') needs(need)
  if (!again) return
  if (need && need === was) { chat.still = true; tell('Still not found.') } else if (!need) tell('Ready. Ask Claude about these notes.')
}

export async function install() {
  const ended = await run({ words: HELPER, title: 'Install the helper', slot: 'acp-install' })
  if (ended?.code === 0) await check()
}
export const signIn = () => run({ words: ['claude'], title: 'Claude Code', slot: 'acp-signin' })

const push = (item: Item) => {
  chat.items.push(item)
  if (chat.items.length > 500) chat.items.splice(0, 100)
}
const note = (text: string) => { if (text) { push({ kind: 'note', text }); tell(visible(text)) } }
/** The newest: only the chat that runs now asks and is answered. */
const find = (id: number) => chat.items.findLast((i): i is Change => i.kind === 'change' && i.id === id)

export async function send(): Promise<void> {
  const text = chat.draft.trim()
  if (!text || working()) return
  if (!(await save())) return // what stopped it is shown already
  if (chat.now === 'off') {
    if (!(await trust(['claude-agent-acp'])) || chat.now !== 'off') return
    chat.need = null
    chat.now = 'starting'; tell('Starting Claude Code…')
    const mine = ++round
    try {
      const out = (bytes: ArrayBuffer) => { if (mine === round) hear(JSON.parse(new TextDecoder().decode(bytes))) }
      const need = await call<typeof chat.need>('acp_start', { out: isTauri() ? new Channel<ArrayBuffer>(out) : out })
      if (mine !== round) return
      if (need) { ended(''); return needs(need) }
    } catch (e) {
      if (mine === round) { ended(''); note(`Couldn’t start Claude: ${e}`) }
      return
    }
  }
  sent = text; heard = ''
  push({ kind: 'you', text })
  if (chat.draft.trim() === text) chat.draft = ''
  chat.now = 'working'
  try { await call('acp_prompt', { text }) } catch (e) { giveBack(); ended(String(e)) }
}

/** A message that got no answer goes back to where it was typed. */
function giveBack() {
  const i = chat.items.findLastIndex((x) => x.kind === 'you')
  if (i >= 0) chat.items.splice(i, 1)
  chat.draft ||= sent
}

function ended(why: string) {
  round++
  flushText()
  chat.now = 'off'; chat.doing = ''
  if (why) note(`${why}. Your next message starts a new chat; Claude won’t remember this one.`.replace(/([.!?])\. Your/, '$1 Your'))
}

// Words come in small pieces. Drawing each would redo the whole answer every time.
let piled = '', timer: ReturnType<typeof setTimeout> | undefined
function flushText() {
  clearTimeout(timer); timer = undefined
  const text = piled
  piled = ''
  if (!text) return
  const last = chat.items[chat.items.length - 1]
  if (last?.kind === 'claude' && last.text.length < 50_000) last.text += text
  else push({ kind: 'claude', text })
}

function hear(m: Said) {
  if (m.kind === 'text') {
    piled += m.text; if (heard.length <= 600) heard += m.text
    chat.doing = ''
    timer ??= setTimeout(flushText, 60)
    return
  }
  flushText()
  if (m.kind === 'doing') chat.doing = visible(m.text)
  else if (m.kind === 'note') note(m.text)
  else if (m.kind === 'ask') asked(m)
  else if (m.kind === 'settled') settled(m)
  else if (m.kind === 'turn') {
    chat.now = 'ready'; chat.doing = ''
    if (m.signin) { giveBack(); ended(''); needs('signin') }
    else if (m.why) note(m.why)
    else tell(heard ? `Claude: ${visible(heard.slice(0, 600))}${heard.length > 600 ? '… The rest is in the chat.' : ''}` : 'Claude has finished.')
  } else if (m.kind === 'end' && chat.now !== 'starting') ended(m.why) // while starting, acp_start gives the reason
}

let cards = 0
function asked(m: Said & { kind: 'ask' }) {
  const old = m.old === null ? undefined : find(m.old)
  if (old) old.how = 'stale'
  const diff = diffRows(m.before, m.after)
  push({ kind: 'change', key: ++cards, id: m.id, path: m.path, made: m.before === null, ...diff, auto: m.auto, undo: false, how: 'open', soon: true, problem: '', ends: m.ends, always: false })
  const c = find(m.id)!
  chat.doing = ''
  if (m.auto) return void answer(c, true)
  setTimeout(() => (c.soon = false), 700)
  tell(`${old ? 'The file changed, so look again. ' : ''}Claude wants to ${c.made ? 'make' : 'change'} ${visible(m.path)}: ${lines(c)}.${c.ends ? ` ${ENDS}` : ''} Accept or reject it in the panel.`)
}
export const ENDS = 'It also changes how the lines of this file end, between the Windows and the Unix way.'
export const lines = (c: Change) => [c.added && `${c.added} ${c.added === 1 ? 'line' : 'lines'} added`, c.removed && `${c.removed} removed`].filter(Boolean).join(', ') || 'nothing visible changes'

function settled(m: Said & { kind: 'settled' }) {
  const c = find(m.id)
  if (!c || c.how === 'stale') return
  c.how = m.how; c.undo = m.undo
  tell(`${visible(c.path)}: ${outcome(c)}`)
}
export const outcome = (c: Change) => ({
  open: '', sent: 'Accepted, Claude is writing it…', rejected: 'Rejected. Nothing was written.', withdrawn: 'Dropped before you answered. Nothing was written.',
  written: !c.auto ? 'Written.' : c.undo ? 'Written without asking. Open the file to undo it.' : c.made ? 'Written without asking.' : 'Written without asking. The old version is in the file’s history.',
  differs: 'What Claude wrote isn’t what was shown here. Open the file to check it; the old version is in its history.',
  failed: 'Accepted, but Claude didn’t write it. The file is as it was.', stale: 'Out of date: the file changed since. Nothing was written.',
})[c.how]

export async function answer(c: Change, yes: boolean) {
  if (c.how !== 'open') return
  c.how = 'sent'; c.problem = ''
  try {
    // Claude writes to the file, so what is typed must be in it, and in the change that was shown.
    if (yes && !(await save())) throw 'What you typed couldn’t be saved, so nothing was accepted.'
    if (yes && c.always) chat.always = await call<boolean>('acp_always', { on: true })
    await call('acp_answer', { id: c.id, yes })
  } catch (e) {
    if (c.how !== 'sent') return
    c.how = 'open'; c.soon = false; c.problem = String(e)
    tell(c.problem)
  }
}

export async function askAgain() {
  try { chat.always = await call<boolean>('acp_always', { on: false }) } catch (e) { note(String(e)) }
}

export async function stop() {
  if (chat.now === 'starting') { ended(''); await end() }
  else if (chat.now === 'working') { chat.now = 'stopping'; await call('acp_stop', { end: false }).catch((e) => note(String(e))) }
}
const end = () => call('acp_stop', { end: true }).catch((e) => note(String(e)))

export async function newChat() {
  ended('')
  chat.items = []; tell('New chat.')
  await end()
}
