// The Run commands for the browser mock.
import type { With } from './mock'

export const runCommands = (_: With): Record<string, (a: any) => unknown> => {
  const mock = () => (window as any).__mock
  return {
    run_commands: () => ({ ...(mock().runCommands ??= {}) }),
    set_run_command: (a) => {
      const all = (mock().runCommands ??= {})
      if (a.command) all[a.ending] = a.command
      else delete all[a.ending]
      return null
    },
    // Where the block would be written; `snippets` is what a check reads back.
    run_snippet: (a) => {
      if (!mock().trusted) throw "this folder isn't trusted to run programs"
      const all = (mock().snippets ??= []), path = `/tmp/orbis-run/snippet-${all.length + 1}.${a.ending}`
      all.push({ path, code: a.code })
      return path
    },
  }
}
