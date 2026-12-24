// The New agent menu in the real app. No agent is started: what would be run is asked for, and the
// server it names is started the way an agent would, to see that it answers.
import { spawn } from 'node:child_process'
import { readFileSync, realpathSync, rmSync } from 'node:fs'

export default async ({ check, js, exe, until, shot, click, key }) => {
  const words = (agent) => js(`return window.__TAURI_INTERNALS__.invoke('agent_words', { agent: ${JSON.stringify(agent)} })`)
  const root = await js(`return (await window.__TAURI_INTERNALS__.invoke('folder_info')).root`)

  const claude = await words('claude')
  check('claude is given a servers file, without --strict-mcp-config', claude.length === 3 && claude[0] === 'claude' && claude[1] === '--mcp-config', JSON.stringify(claude))
  const server = JSON.parse(readFileSync(claude[2], 'utf8')).mcpServers.orbis
  check('the file names this program and the open folder', realpathSync.native(server.command).toLowerCase() === realpathSync.native(exe).toLowerCase() && server.args.join('|') === `mcp|-root|${root}`, JSON.stringify(server))

  const p = spawn(server.command, server.args, { stdio: ['pipe', 'pipe', 'inherit'] })
  let said = ''
  p.stdout.on('data', (d) => (said += d))
  p.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'claude-code', version: '1' } } }) + '\n')
  check('and that server answers', await until(() => said.includes('"serverInfo"'), 20000), said.slice(0, 200))
  p.stdin.end()
  rmSync(claude[2], { force: true })

  const codex = await words('codex')
  check('codex is given TOML for the same server', codex[0] === 'codex' && codex[2].startsWith('mcp_servers.orbis.command = ') && codex[4].includes(`'mcp', '-root', '`), JSON.stringify(codex))
  check('asking starts nothing', (await js(`return (await window.__TAURI_INTERNALS__.invoke('terminal_busy')).map((b) => b.name).join()`)).search(/claude|codex|gemini/) < 0)

  // Only opened: choosing an entry would start the person's real agent.
  if (await js(`return !document.querySelector('.terminal')?.offsetHeight`)) await key('`', 'Backquote', 2, 192)
  await click(`document.querySelector('.terminal [aria-label="New agent"]')`)
  check('the menu lists the three agents', await until(() => js(`return document.querySelectorAll('[role=menu][aria-label="New agent"] [role=menuitem]').length === 3`)))
  await shot('agents-menu')
  await key('Escape', 'Escape', 0, 27)
}
