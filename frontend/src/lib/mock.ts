// Development only: a small in-memory vault so the UI runs in a plain browser
// (scripts/ui-check.mjs). `window.__mock.write(path, content)` plays the outside agent.
import type { Card, Edge } from './api'
import { findCommands } from './mockFind'
import { runCommands } from './mockRun'
import { agentCommands } from './mockAgents'
import { acpCommands } from './mockAcp'
import { gitCommands } from './mockGit'
import { lspCommands } from './mockLsp'
import { updateCommands } from './mockUpdate'
import { projectCommands } from './mockProject'

const files = new Map<string, string>()
const versions = new Map<string, { id: string; content: string }[]>()
const changes = new Map<string, { path: string; by: string; at: string; base: string | null; revision: string }>()
const dirs = new Set(['notes', 'notes/ideas', 'pages', 'pdfs'])
const listeners = new Set<(paths: string[]) => void>()
let stamp = 0
let brought: import('./api').Brought | null = null

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))
const emit = (paths: string[]) => setTimeout(() => listeners.forEach((f) => f(paths)), 30)
function rev(s: string): string {
  let h = 2166136261
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619)
  return (h >>> 0).toString(16) + '-' + s.length
}
function read(path: string): string {
  const c = files.get(path)
  if (c === undefined) throw `open ${path}: not found`
  return c
}
function write(path: string, content: string, silent = false) {
  const old = files.get(path)
  if (old !== undefined) {
    const v = versions.get(path) ?? []
    const id = new Date().toISOString().replace(/[-:.]/g, '').replace('Z', `${String(++stamp).padStart(3, '0')}Z`)
    versions.set(path, [{ id, content: old }, ...v].slice(0, 20))
  }
  files.set(path, content)
  if (!silent) emit([path])
}

/** An agent edits (or creates) a file, as over MCP. */
function agent(path: string, content: string, by = 'claude-code') {
  const had = files.has(path)
  write(path, content)
  changes.set(path, { path, by, at: new Date().toISOString(), base: had ? versions.get(path)![0].id : null, revision: rev(content) })
}

for (let i = 1; i <= 300; i++) files.set(`notes/note-${i}.md`, `---\ntitle: Note ${i}\nsummary: Filler note ${i}.\n---\n# Note ${i}\n`)
files.set('notes/auth-decision.md', '---\ntitle: Validate tokens at the edge\nsummary: Gateway validates JWTs.\ntags: auth\n---\n# Validate tokens at the edge\n')
files.set('pages/architecture.html', '<!doctype html><title>Collections architecture</title><h1>Architecture</h1>')
let long = '---\ntitle: Long handbook\nsummary: A long note to test scrolling, links and slides.\ntags: auth\n---\n# Long handbook\n\nJump to [the architecture page](../pages/architecture.html) or [[auth-decision]].\n\n'
for (let i = 1; i <= 40; i++) long += `## Section ${i}\n\nParagraph ${i}. Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.\n\n`
files.set('notes/long-handbook.md', long + 'THE-END-MARKER\n')
let page = '<!doctype html><title>Long report</title><body style="font-family:system-ui;padding:24px">'
for (let i = 1; i <= 80; i++) page += `<h2>Block ${i}</h2><p>Report row ${i} with enough text to fill the line.</p>`
files.set('pages/long-report.html', page)

// A three-page PDF, built here so the Linux (pdf.js) viewer can be checked.
function pdf(): string {
  const objs = ['<</Type/Catalog/Pages 2 0 R>>', '<</Type/Pages/Kids[3 0 R 4 0 R 5 0 R]/Count 3>>',
    ...[1, 2, 3].map(() => '<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]>>')]
  let s = '%PDF-1.4\n'
  const at = objs.map((o, i) => { const off = s.length; s += `${i + 1} 0 obj${o}endobj\n`; return off })
  const xref = s.length
  s += `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n` + at.map((o) => `${String(o).padStart(10, '0')} 00000 n \n`).join('')
  return s + `trailer<</Size ${objs.length + 1}/Root 1 0 R>>\nstartxref\n${xref}\n%%EOF\n`
}
files.set('pdfs/blank.pdf', pdf())

function card(path: string): Card {
  const c = read(path)
  const fm = c.match(/^---\r?\n([\s\S]*?)\r?\n---/)?.[1] ?? ''
  const get = (k: string) => fm.match(new RegExp(`^${k}: *(.*)$`, 'm'))?.[1] ?? ''
  const type = /\.(md|markdown|txt)$/i.test(path) ? 'note' : /\.pdf$/i.test(path) ? 'pdf' : /\.(png|jpe?g|gif|webp|svg)$/i.test(path) ? 'image' : /\.html?$/i.test(path) ? 'page' : /\.excalidraw$/i.test(path) ? 'drawing' : 'file'
  return {
    path, type, title: get('title') || c.match(/<title>(.*?)<\/title>/)?.[1] || (/\.md$/i.test(path) && c.match(/^# +((?!.*\{\{).+)$/m)?.[1]) || path.split('/').pop()!.replace(/\.(md|excalidraw|view\.json)$/, ''),
    // the words in a drawing, so the mock's search finds them too
    summary: get('summary') || (type === 'drawing' ? [...c.matchAll(/"text": *"([^"]*)"/g)].map((w) => w[1]).join(' ') : ''), tags: get('tags') ? get('tags').split(', ') : undefined,
    aliases: get('aliases') ? get('aliases').split(', ') : undefined,
    created_by: 'human', updated: '2026-01-01T00:00:00Z',
  }
}
/** As `as_text` in src-tauri/src/gui.rs; each character here stands for a byte, and � for one that isn't UTF-8. */
const whyNot = (path: string, raw: string) => (path.endsWith('.pdf') ? 'binary' : /^(\xff\xfe|\xfe\xff)/.test(raw) ? 'utf16' : raw.includes('\0') ? 'binary'
  : raw.includes('\ufffd') ? 'encoding' : raw.length > 8 << 20 ? 'big' : null)
const all = () => [...files.keys()].map(card)
const CARD_KEYS = ['title', 'summary', 'tags', 'project', 'links', 'created_by', 'session']
const FM = /^---\r?\n([\s\S]*?)\r?\n?---\r?\n/
function props(path: string): Record<string, any> {
  const out: Record<string, any> = {}
  for (const line of read(path).match(FM)?.[1].split('\n') ?? []) {
    const m = line.match(/^([^:#\s][^:]*):\s*(.*?)\r?$/)
    if (!m || CARD_KEYS.includes(m[1])) continue
    try { out[m[1]] = JSON.parse(m[2]) } catch { out[m[1]] = m[2] }
  }
  return out
}
function setProperty(path: string, key: string, value: unknown) {
  const text = read(path), fm = text.match(FM)
  const lines = (fm?.[1] ?? '').split('\n').filter(Boolean)
  const at = lines.findIndex((l) => l.startsWith(`${key}:`))
  const line = value === null ? [] : [`${key}: ${typeof value === 'string' && !/^["\[{]|^(true|false|\d+)$/.test(value) ? value : JSON.stringify(value)}`]
  lines.splice(at < 0 ? lines.length : at, at < 0 ? 0 : 1, ...line)
  const body = fm ? text.slice(fm[0].length) : text
  write(path, lines.length ? `---\n${lines.join('\n')}\n---\n${body}` : body)
}
const linked: Edge[] = []
const edges = (): Edge[] => [
  ...linked,
  { from: 'notes/long-handbook.md', to: 'pages/architecture.html', kind: 'link' },
  { from: 'notes/long-handbook.md', to: 'notes/auth-decision.md', kind: 'link' },
]

let view: Window | null = null

// A pretend shell: it echoes, prints errors with a file name in them, floods, stays busy, and exits.
type Shell = { say: (s: string) => void; line: string; size: string; busy: string; program?: boolean; behind: number; end: (code: number) => void }
const terminals = new Map<number, Shell>()
let lastTerminal = 0
function shellKey(id: number, s: Shell, k: string) {
  const prompt = () => s.say('mock> ')
  if (k === '\x03') { s.busy = ''; s.line = ''; s.say('^C\r\n'); return prompt() }
  if (s.busy) return
  if (k === '\x7f') { if (s.line) { s.line = s.line.slice(0, -1); s.say('\b \b') } return }
  if (k !== '\r') { s.line += k; return s.say(k) }
  const [cmd, ...rest] = s.line.trim().split(' ')
  s.line = ''; s.say('\r\n')
  if (cmd === 'exit') return s.end(Number(rest[0] ?? 0))
  if (cmd === 'serve') { s.busy = 'serve'; return s.say('serving') }
  if (cmd === 'size') s.say(s.size + '\r\n')
  if (cmd === 'fail') s.say(`\x1b[31merror\x1b[0m in notes/long-handbook.md:${read('notes/long-handbook.md').trimEnd().split('\n').length - 2} and nowhere/none.md:9\r\n`)
  if (cmd === 'echo') s.say(rest.join(' ') + '\r\n')
  if (cmd === 'flood') for (let i = 0; i < 3000; i++) s.say(`line ${i}\r\n`)
  prompt()
}

export async function invoke(cmd: string, a: Record<string, any>): Promise<unknown> {
  switch (cmd) {
    case 'root': return 'mock'
    case 'terminal_setup': terminals.clear(); return { shells: [{ name: 'Mock shell' }, { name: 'Other shell' }], windows: 0 }
    case 'terminal_open': {
      const id = ++lastTerminal, enc = new TextEncoder()
      const s: Shell = { line: '', size: `${a.cols}x${a.rows}`, busy: '', behind: 0, end: (code) => { terminals.delete(id); a.out({ exit: code }) },
        say: (t) => { const b = enc.encode(t); s.behind += b.length; a.out(b.buffer) } }
      terminals.set(id, s)
      setTimeout(() => s.say(`${a.shell} ready\r\nmock> `), 20)
      return id
    }
    // A pretend program: it prints its words and ends. A word with "serve" in it goes on until Ctrl+C, one with "fail" ends with 1.
    case 'terminal_run': {
      const { trusted, programs } = (window as any).__mock
      if (!trusted) throw "this folder isn't trusted to run programs"
      if (!programs.includes(a.words[0])) throw `${a.words[0]} isn't installed on this computer`
      const id = ++lastTerminal, enc = new TextEncoder(), all = a.words.join(' ')
      const s: Shell = { line: '', size: '', busy: a.words[0], program: true, behind: 0, end: (code) => { terminals.delete(id); a.out({ exit: code }) }, say: (t) => a.out(enc.encode(t).buffer) }
      terminals.set(id, s)
      ;(window as any).__mock.ran.push({ words: a.words, env: a.env })
      const go = () => { s.say(`ran ${all}\r\n`); if (!all.includes('serve')) s.end(all.includes('fail') ? 1 : 0) }
      if ((window as any).__mock.quick) { go(); await sleep(50) } // over before its id is known
      else setTimeout(go, 20)
      return id
    }
    case 'programs': return a.names.filter((n: string) => (window as any).__mock.programs.includes(n))
    case 'trusted': return (window as any).__mock.trusted
    case 'trust_folder': (window as any).__mock.trusted = true; return null
    case 'terminal_write': { const s = terminals.get(a.id); if (s) for (const k of a.data) { if (s.program) { if (k === '\x03') { s.say('^C\r\n'); s.end(130); break } } else shellKey(a.id, s, k) } return null }
    case 'terminal_drawn': { const s = terminals.get(a.id); if (s) s.behind -= a.n; return null }
    case 'terminal_resize': { const s = terminals.get(a.id); if (s) s.size = `${a.cols}x${a.rows}`; return null }
    case 'terminal_close': terminals.delete(a.id); return null
    case 'terminal_busy': return [...terminals].filter(([, s]) => s.busy).map(([id, s]) => ({ id, name: s.busy }))
    case 'cards': return all()
    case 'search': {
      const words = String(a.q).toLowerCase().split(/\s+/)
      return all().filter((c) => words.every((w) => `${c.title} ${c.summary}`.toLowerCase().includes(w))).slice(0, 50)
    }
    case 'open_doc': {
      const raw = read(a.path), why = whyNot(a.path, raw), content = why ? '' : raw
      return { props: /\.md$/i.test(a.path) ? props(a.path) : {}, card: card(a.path), content, text: !why, why, size: raw.length, revision: rev(raw) }
    }
    case 'save_content': {
      await sleep(150)
      if ((window as any).__mock.failSave) throw (window as any).__mock.failSave
      if (rev(read(a.path)) !== a.revision) throw `CONFLICT: ${a.path} changed since you read it`
      write(a.path, a.content)
      return rev(a.content)
    }
    case 'save_image': {
      const b = a.bytes as Uint8Array
      const ext = b[0] === 0x89 ? 'png' : b[0] === 0xff ? 'jpg' : b[0] === 0x47 ? 'gif' : b[0] === 0x52 ? 'webp' : ''
      if (!ext) throw 'that isn\'t an image'
      let path = `images/pasted.${ext}`
      for (let i = 2; files.has(path); i++) path = `images/pasted-${i}.${ext}`
      write(path, Array.from(b, (c) => String.fromCharCode(c)).join(''))
      return path
    }
    case 'save_card': {
      if ((window as any).__mock.failCard) throw (window as any).__mock.failCard
      const c = a.card as Card
      const body = read(c.path).replace(/^---\r?\n[\s\S]*?\r?\n---\r?\n/, '')
      write(c.path, `---\ntitle: ${c.title}\nsummary: ${c.summary}\ntags: ${(c.tags ?? []).join(', ')}\n---\n${body}`)
      return rev(read(c.path))
    }
    case 'set_title': {
      const c = read(a.path), line = `title: ${a.title}`
      if (/\.html?$/i.test(a.path)) write(a.path, c.replace(/<title>.*?<\/title>/, `<title>${a.title}</title>`))
      else if (/^---\r?\n/.test(c)) write(a.path, /^title:.*$/m.test(c) ? c.replace(/^title:.*$/m, line) : c.replace(/^---\r?\n/, `---\n${line}\n`))
      else write(a.path, `---\n${line}\n---\n${c}`)
      return null
    }
    case 'save_export': {
      const base = String(a.path).replace(/\.excalidraw$/i, '')
      let to = `${base}.${a.ext}`
      for (let i = 2; files.has(to); i++) to = `${base}-${i}.${a.ext}`
      write(to, new TextDecoder().decode(new Uint8Array(a.data)))
      return to
    }
    case 'create': {
      if (a.kind === 'drawing') {
        const dir = a.folder ?? 'artifacts'
        let path = `${dir ? dir + '/' : ''}untitled.excalidraw`
        for (let i = 2; files.has(path); i++) path = `${dir ? dir + '/' : ''}untitled-${i}.excalidraw`
        write(path, '{"type":"excalidraw","version":2,"source":"orbis","elements":[],"appState":{"viewBackgroundColor":"#ffffff"},"files":{}}')
        return path
      }
      const dir = a.folder ?? (a.kind === 'note' ? 'notes' : 'pages'), ext = a.kind === 'note' ? 'md' : 'html'
      const title = a.title || 'Untitled'
      let path = `${dir ? dir + '/' : ''}untitled.${ext}`
      for (let i = 2; files.has(path); i++) path = `${dir ? dir + '/' : ''}untitled-${i}.${ext}`
      write(path, a.kind === 'note' ? `# ${title}\n\n` : `<!doctype html>\n<title>${title}</title>\n<h1>${title}</h1>\n`)
      return path
    }
    case 'trash': {
      if (!confirm(`Move ${a.path} to the recycle bin?`)) return false
      files.delete(a.path); emit([a.path])
      return true
    }
    case 'neighbors': {
      const es = edges().filter((e) => e.from === a.path || e.to === a.path)
      const paths = [a.path, ...es.map((e) => (e.from === a.path ? e.to : e.from))]
      return { cards: paths.filter((p) => files.has(p)).map(card), edges: es }
    }
    case 'graph': return { nodes: all().map((c) => ({ id: c.path, label: c.title, kind: c.type })), edges: edges() }
    case 'history': return (versions.get(a.path) ?? []).map((v) => v.id)
    case 'restore': write(a.path, versions.get(a.path)!.find((v) => v.id === a.id)!.content); return null
    case 'folder_info': return { root: 'C:\\Users\\you\\Orbis', name: 'Orbis', recent: [{ path: 'D:\\Obsidian', name: 'Obsidian' }] }
    case 'open_folder': return a.path
    case 'reveal': return null
    case 'folders': return [...dirs].sort()
    case 'create_folder': if (dirs.has(a.path)) throw `${a.path} already exists`; dirs.add(a.path); return null
    case 'rename': {
      if (files.has(a.to)) throw `${a.to} already exists`
      files.set(a.to, read(a.path)); files.delete(a.path)
      const v = versions.get(a.path), m = changes.get(a.path)
      if (v) { versions.set(a.to, v); versions.delete(a.path) }
      if (m) { changes.set(a.to, { ...m, path: a.to }); changes.delete(a.path) }
      const stem = (p: string) => p.split('/').pop()!.replace(/\.md$/, '')
      const updated: string[] = []
      for (const [p, c] of files) {
        const next = c.replaceAll(`[[${stem(a.path)}]]`, `[[${stem(a.to)}]]`)
        if (next !== c && /\.md$/.test(p)) { write(p, next, true); updated.push(p) }
      }
      emit([a.path, a.to, ...updated])
      return { path: a.to, updated, failed: [], left: (window as any).__mock.left ?? [] }
    }
    case 'rename_folder': {
      if (dirs.has(a.to)) throw `${a.to} already exists`
      const next = (p: string) => (p === a.path || p.startsWith(`${a.path}/`) ? a.to + p.slice(a.path.length) : p)
      for (const d of [...dirs]) if (next(d) !== d) { dirs.delete(d); dirs.add(next(d)) }
      const paths = [...files.keys()].filter((p) => next(p) !== p)
      for (const p of paths) {
        files.set(next(p), files.get(p)!); files.delete(p)
        const v = versions.get(p)
        if (v) { versions.set(next(p), v); versions.delete(p) }
      }
      emit([])
      return { path: a.to, updated: [], failed: [], left: [] }
    }
    case 'trash_folder': {
      if (!confirm(`Move ${a.path} and everything in it to the recycle bin?`)) return false
      const inside = (p: string) => p === a.path || p.startsWith(`${a.path}/`)
      for (const d of [...dirs]) if (inside(d)) dirs.delete(d)
      for (const p of [...files.keys()]) if (inside(p)) files.delete(p)
      emit([])
      return true
    }
    case 'rows': return [...files.keys()]
      .filter((p) => /\.md$/i.test(p) && (a.folder ? p.startsWith(`${a.folder}/`) : !p.startsWith('templates/')))
      .sort().map((p) => ({ path: p, title: card(p).title, updated: 0, props: props(p) }))
    case 'set_property': setProperty(a.path, a.key, a.value); return null
    case 'set_capture_shortcut': return null
    case 'capture_close': (window as any).__captureClosed = true; return null
    case 'capture_append': {
      const d = new Date(), path = `notes/daily/${d.toLocaleDateString('sv')}.md`, body = String(a.text).trim()
      if (body) {
        const old = files.get(path) ?? `# ${d.toLocaleDateString('sv')}\n\n`
        write(path, `${old}${old.endsWith('\n') ? '' : '\n'}- ${d.toTimeString().slice(0, 5)} ${body.replace(/\n/g, '\n  ')}\n`)
      }
      ;(window as any).__captureClosed = true
      return null
    }
    case 'create_text': if (!files.has(a.path)) write(a.path, a.content); return null
    case 'references': {
      const stem = a.path.split('/').pop()!.replace(/\.md$/, ''), title = card(a.path).title.toLowerCase()
      const linked: unknown[] = [], mentions: unknown[] = []
      for (const [p, c] of files) {
        if (p === a.path || !p.endsWith('.md')) continue
        const lines = c.split('\n'), link = lines.find((l) => l.includes(`[[${stem}`) || l.includes(`${stem}.md)`))
        const said = lines.find((l) => l.toLowerCase().includes(title))
        if (link) linked.push({ path: p, line: link.trim() })
        else if (said) mentions.push({ path: p, line: said.trim() })
      }
      return { linked, mentions }
    }
    case 'set_block_external': return null
    case 'import_paths': return []
    case 'version_content': return versions.get(a.path)!.find((v) => v.id === a.id)!.content
    case 'agent_changes': return [...changes.values()].filter((c) => files.has(c.path) && rev(read(c.path)) === c.revision).sort((x, y) => y.at.localeCompare(x.at))
    case 'keep_change': changes.delete(a.path); return null
    case 'undo_change': {
      const c = changes.get(a.path)!
      changes.delete(a.path)
      if (c.base === null) { files.delete(a.path); emit([a.path]); return false }
      write(a.path, versions.get(a.path)!.find((v) => v.id === c.base)!.content)
      return true
    }
    case 'agent_command': return 'claude mcp add orbis --scope user -- "C:\\Program Files\\Orbis\\orbis.exe" mcp -root "C:\\Users\\you\\Orbis"'
    case 'import_files': return []
    case 'export_zip': return ''
    case 'open_external': (window as any).__mock.opened = a.url; return null
    case 'import_zip': case 'set_fullscreen': return null
    case 'memory_mode': return ''
    case 'bring_preview':
      brought = { folder: a.kind === 'notion' ? 'Notion' : 'My notes', pages: 3, databases: a.kind === 'notion' ? 1 : 0, files: 2, skipped: [{ name: '../evil.md', reason: 'points outside the folder' }] }
      return brought
    case 'bring_import': {
      write(`${brought!.folder}/Home.md`, '# Home\n\nImported.\n')
      return brought
    }
    // The mock has "one screen"; `anyway` opens the presenter view as a browser window.
    case 'presenter': {
      if (!a.open) { view?.close(); view = null; return false }
      if (!a.anyway) return false
      view = window.open('#presenter', 'orbis-presenter', 'width=1100,height=720')
      return !!view
    }
    case 'export_html': (window as any).__mock.exported = { name: a.name, html: a.html }; return `C:\\Users\\you\\${a.name}`
    default: {
      const with_ = { files, write, rev, emit }
      const more = { ...findCommands(files, write, rev), ...runCommands(with_), ...agentCommands(with_), ...gitCommands(with_), ...updateCommands(with_), ...projectCommands(with_), ...lspCommands(with_), ...acpCommands(with_) }[cmd]
      if (more) return more(a)
      throw `unknown command ${cmd}`
    }
  }
}

export const vaultURL = (path: string) => {
  const image = path.match(/\.(png|jpe?g|gif|webp)$/i)?.[1].toLowerCase().replace('jpg', 'jpeg')
  if (image) return `data:image/${image};base64,${btoa(files.get(path) ?? '')}`
  const type = path.endsWith('.pdf') ? 'application/pdf' : 'text/html'
  return `data:${type};charset=utf-8,${encodeURIComponent(files.get(path) ?? '')}`
}

export function onVaultChanged(cb: (paths: string[]) => void) {
  listeners.add(cb)
  return () => void listeners.delete(cb)
}

/** What the pieces' own mocks (mockRun.ts, mockGit.ts…) get to work with. */
export type With = { files: Map<string, string>; write: (path: string, content: string) => void; rev: (s: string) => string; emit: (paths: string[]) => void }

// trusted: whether programs may run here; programs: what is installed; ran: what terminal_run was given.
;(window as any).__mock = { trusted: false, programs: ['python', 'node', 'git', 'claude'], ran: [], link: (from: string, to: string) => { linked.push({ from, to, kind: 'link' }) }, write, agent, read: (p: string) => files.get(p), remove: (p: string) => { files.delete(p); emit([p]) } }
