// The agent commands for the browser mock.
import type { With } from './mock'

const exe = 'C:\\Program Files\\Orbis\\orbis.exe', root = 'C:\\Users\\you\\Orbis'
export const agentCommands = (_: With): Record<string, (a: any) => unknown> => ({
  agent_words: ({ agent }) => agent === 'claude' ? ['claude', '--mcp-config', 'C:\\Users\\you\\AppData\\Roaming\\dev.orbis.desktop\\agents\\claude-1.json']
    : agent === 'codex' ? ['codex', '-c', `mcp_servers.orbis.command = '${exe}'`, '-c', `mcp_servers.orbis.args = ['mcp', '-root', '${root}']`]
    : [agent],
})
