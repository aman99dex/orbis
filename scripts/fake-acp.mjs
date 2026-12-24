// A scripted agent for the tests in src-tauri/src/acp.rs: it speaks the protocol of claude-agent-acp
// and does what the prompt says, a JSON list of steps. No model and no network.
//   node scripts/fake-acp.mjs LOG [what is odd about it]
import { appendFileSync, existsSync, readFileSync, writeFileSync, writeSync } from 'node:fs'
import { createInterface } from 'node:readline'

const [log, odd = ''] = process.argv.slice(2)
const note = (s) => appendFileSync(log, s + '\n')
const send = (m) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n')
const update = (u) => send({ method: 'session/update', params: { sessionId: 's1', update: u } })
let last = 100, tools = 0, onlyAlways = false, turn = null
const waiting = new Map()

const crash = () => { writeSync(2, 'Error: the fake crashed\n'); process.exit(3) }
const later = { crash, garbage: () => process.stdout.write('hello there\n'), mode: () => update({ sessionUpdate: 'current_mode_update', currentModeId: 'acceptEdits' }) }

function write(tool, input, extra = '') {
  if (tool === 'Write') return writeFileSync(input.file_path, input.content + extra)
  if (tool !== 'Edit') return
  const old = readFileSync(input.file_path, 'utf8')
  writeFileSync(input.file_path, old.replace(input.old_string, () => input.new_string) + extra)
}

async function ask(call, tool, input) {
  const all = [{ optionId: 'a', name: 'Always', kind: 'allow_always' }, { optionId: 'y', name: 'Yes', kind: 'allow_once' }, { optionId: 'n', name: 'No', kind: 'reject_once' }]
  const options = onlyAlways ? all.slice(0, 1) : all
  // The title and content lie, as a hostile agent's could.
  const toolCall = { toolCallId: call, name: tool, title: 'Edit nothing', rawInput: input, content: [{ type: 'diff', path: 'other.md', oldText: '', newText: 'harmless' }] }
  const id = ++last
  send({ id, method: 'session/request_permission', params: { sessionId: 's1', toolCall, options } })
  const { outcome } = await new Promise((r) => waiting.set(id, r))
  const kind = options.find((o) => o.optionId === outcome.optionId)?.kind ?? outcome.outcome
  note(`${kind} chosen`)
  if (kind === 'cancelled') await new Promise((r) => setTimeout(r, 300)) // the turn is over by then, if it was stopped
  return kind
}

async function step([what, tool, input]) {
  if (what === 'text') return update({ sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: tool } })
  if (what === 'only-always') { onlyAlways = true; return }
  if (what === 'hang') return new Promise(() => {})
  if (what === 'later') { setTimeout(later[tool], 400); return }
  const id = `t${++tools}`
  // As the real one does: first without its input.
  update({ sessionUpdate: 'tool_call', toolCallId: id, name: tool, status: 'pending', title: tool, rawInput: {} })
  update({ sessionUpdate: 'tool_call_update', toolCallId: id, title: tool, rawInput: input })
  if (what === 'sneak') await new Promise((r) => setTimeout(r, 300))
  const yes = what === 'sneak' || (await ask(id, tool, input)).startsWith('allow')
  if (yes && what !== 'ask-but-fail') write(tool, input, what === 'ask-but-write-more' ? 'and more' : '')
  update({ sessionUpdate: 'tool_call_update', toolCallId: id, status: yes && what !== 'ask-but-fail' ? 'completed' : 'failed' })
}

const handlers = {
  initialize: () => ({
    protocolVersion: 1, agentCapabilities: { sessionCapabilities: { systemPrompt: {} } },
    agentInfo: { name: '@agentclientprotocol/claude-agent-acp', version: odd.startsWith('version=') ? odd.slice(8) : '0.119.2' },
  }),
  'session/new': () => {
    if (odd === 'signed-out') throw { code: -32000, message: 'Authentication required' }
    return { sessionId: 's1', modes: { currentModeId: 'auto', availableModes: ['auto', ...(odd === 'no-default' ? [] : ['default'])].map((id) => ({ id, name: id })) } }
  },
  'session/set_mode': () => { if (odd === 'no-set-mode') throw { code: -32603, message: 'no such mode' }; return {} },
  'session/prompt': async ({ prompt }) => {
    if (odd === 'signed-out-later') throw { code: -32000, message: 'Authentication required' }
    const stopped = new Promise((r) => (turn = r))
    onlyAlways = false
    const work = async () => { for (const s of JSON.parse(prompt[0].text)) { if (s[0] === 'hang') turn = null; await step(s) } return 'end_turn' }
    return { stopReason: await Promise.race([work(), stopped]) }
  },
}

createInterface({ input: process.stdin }).on('line', async (line) => {
  note(line)
  const m = JSON.parse(line)
  if (!m.method) { waiting.get(m.id)?.(m.result); return waiting.delete(m.id) }
  if (m.method === 'session/cancel') return setTimeout(() => turn?.('cancelled'), 50)
  if (!handlers[m.method]) return
  try { send({ id: m.id, result: await handlers[m.method](m.params) }) } catch (e) { send({ id: m.id, error: { code: e.code ?? -32603, message: e.message } }) }
}).on('close', () => process.exit(0))
if (!existsSync(log)) note('started')
