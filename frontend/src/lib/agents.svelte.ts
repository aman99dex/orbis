// The coding agents installed on this computer, started in a terminal tab connected to Orbis.
import * as api from './api'
import { run } from './jobs'
import type { Command } from './Palette.svelte'

type Agent = { program: string; name: string; install: string; alone?: boolean }
export const AGENTS: Agent[] = [
  { program: 'claude', name: 'Claude Code', install: 'https://code.claude.com/docs/en/setup' },
  { program: 'codex', name: 'Codex', install: 'https://github.com/openai/codex' },
  // alone: nothing but its own settings files can connect it (see agents.rs).
  { program: 'gemini', name: 'Gemini CLI', install: 'https://github.com/google-gemini/gemini-cli', alone: true },
]

/** found is null until the computer has been asked. */
export const agents = $state({ found: null as string[] | null, failed: '' })

export async function look() {
  try {
    const found = await api.programs(AGENTS.map((a) => a.program))
    if (found.join() !== agents.found?.join()) agents.found = found
  } catch (e) { agents.failed = String(e) }
}

export async function start(a: Agent) {
  agents.failed = ''
  try {
    await run({ words: await api.call<string[]>('agent_words', { agent: a.program }), title: a.name })
  } catch (e) { agents.failed = String(e) }
}

export const get = (a: Agent) => api.openExternal(a.install).catch((e) => (agents.failed = String(e)))

export function agentActions(): Command[] {
  queueMicrotask(look) // the palette reads this while it draws; the answer redraws it
  const { found } = agents, words = 'ai coding assistant mcp'
  if (!found) return []
  if (!found.length) return [{ label: 'New agent: none installed, how to get Claude Code', icon: 'agent', words, run: () => get(AGENTS[0]) }]
  return AGENTS.filter((a) => found.includes(a.program))
    .map((a) => ({ label: `New agent: ${a.name}${a.alone ? ' (not connected to Orbis)' : ''}`, icon: 'agent', words, run: () => start(a) }))
}
