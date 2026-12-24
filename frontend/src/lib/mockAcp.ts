// The agent panel for the browser mock. `window.__mock.acp.say(message)` says what Rust would.
import type { With } from './mock'

type Ask = { path: string; before: string | null; after: string }
const acp = { calls: [] as [string, any][], say: (_: object) => {}, asks: new Map<number, Ask>(), always: false, start: null as null | string, last: 0, old: false }

export function acpCommands({ files, write }: With): Record<string, (a: any) => unknown> {
  const mock = (window as any).__mock
  mock.acp ??= Object.assign(acp, {
    /** A question, answered as Rust does: a yes writes the file. */
    ask(path: string, after: string, old: number | null = null, ends = false) {
      const id = ++acp.last, before = files.get(path) ?? null
      acp.asks.set(id, { path, before, after })
      acp.say({ kind: 'ask', id, old, path, before, after, ends, auto: acp.always })
      return id
    },
  })
  const did = (cmd: string, f: (a: any) => unknown) => (a: any) => { const { out: _, ...rest } = a; acp.calls.push([cmd, rest]); return f(a) }
  return {
    acp_need: () => (!mock.programs.includes('claude') ? 'claude' : acp.old || !mock.programs.includes('claude-agent-acp') ? 'helper' : null),
    acp_always: ({ on }) => (acp.always = on ?? acp.always),
    acp_start: did('start', ({ out }) => {
      if (!mock.trusted) throw "this folder isn't trusted to run programs"
      if (acp.start?.startsWith('!')) throw acp.start.slice(1)
      acp.last = 0 // the worst it could do: the same ids again
      if (!acp.start) acp.say = (m) => out(new TextEncoder().encode(JSON.stringify(m)).buffer)
      return acp.start
    }),
    acp_prompt: did('prompt', () => null),
    acp_answer: did('answer', ({ id, yes }) => {
      const a = acp.asks.get(id)
      if (!a) return null
      acp.asks.delete(id)
      const now = files.get(a.path) ?? null
      if (yes && now !== a.before) return void mock.acp.ask(a.path, `${now}${a.after.slice(a.before?.length ?? 0)}`, id)
      if (yes) write(a.path, a.after)
      acp.say({ kind: 'settled', id, how: yes ? 'written' : 'rejected', undo: acp.always })
      return null
    }),
    acp_stop: did('stop', ({ end }) => {
      for (const id of acp.asks.keys()) acp.say({ kind: 'settled', id, how: 'withdrawn' })
      acp.asks.clear()
      if (!end) acp.say({ kind: 'turn', why: 'Stopped.', signin: false })
      return null
    }),
  }
}
