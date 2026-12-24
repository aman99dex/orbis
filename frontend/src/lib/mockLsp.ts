// A pretend language server for the browser mock. In a file it looks after, `oops` is an error, `crash`
// ends it, `stray` adds an error at a place that isn't there, and the definition of a word is the first
// `fn word` or `def word` in the folder. `lsp.broken` makes it end at once ('rustup') or answer with
// nothing ('null'), and `lsp.slow` holds a definition back for so many milliseconds;
// the next `lsp.busy` questions are given up on.
// `window.__mock.lsp` tells the checks what was started and what was said to it.
import type { With } from './mock'

const PROGRAMS: Record<string, [string, string]> = {
  rust: ['rust-analyzer', 'Code help for Rust needs a language server. Install rust-analyzer, then try again.'],
  python: ['pyright-langserver', 'Code help for Python needs a language server. Install pyright, basedpyright or pylsp, then try again.'],
}
type Place = { line: number; character: number }
type Server = { name: string; docs: Map<string, string>; say: (m: object) => void; exit: (why: string) => void }
const servers = new Map<number, Server>()
let last = 0
const lsp = { started: [] as string[], stopped: 0, broken: '', slow: 0, busy: 0, heard: [] as { method?: string; [k: string]: any }[] }
queueMicrotask(() => ((window as any).__mock.lsp = lsp))

const offset = (text: string, p: Place) => text.split('\n').slice(0, p.line).reduce((n, l) => n + l.length + 1, 0) + p.character
function word(text: string, p: Place) {
  const line = text.split('\n')[p.line] ?? ''
  return (line.slice(0, p.character).match(/\w*$/)?.[0] ?? '') + (line.slice(p.character).match(/^\w*/)?.[0] ?? '')
}
// As rust-analyzer writes them, which isn't how they were sent.
const theirs = (uri: string) => decodeURIComponent(uri).replace(/ /g, '%20')

const HOVER = `\`\`\`rust
fn helper(n: u32) -> u32
\`\`\`

Adds **one**. <b onclick="window.__pwned = 1">raw</b> <img src="x" onerror="window.__pwned = 2"><style>body { display: none }</style><iframe src="https://a.example"></iframe>

[the docs](https://docs.example/helper) [bad](javascript:window.__pwned=3) <a class="overlay" style="position:fixed;inset:0" href="file:///c:/x">file</a>`

function answer(s: Server, m: any, files: With['files']) {
  lsp.heard.push(m)
  const doc = m.params?.textDocument, reply = (result: unknown) => s.say({ jsonrpc: '2.0', id: m.id, result })
  const text = doc && s.docs.get(doc.uri) || ''
  if (/hover|definition/.test(m.method) && lsp.busy-- > 0) return s.say({ jsonrpc: '2.0', id: m.id, error: { code: -32801, message: 'content modified' } })
  switch (m.method) {
    case 'initialize': return lsp.broken === 'null' ? reply(null) : lsp.broken ? s.exit("error: Unknown binary 'rust-analyzer.exe' in official toolchain 'stable'.") : reply({ capabilities: {
      textDocumentSync: { openClose: true, change: 2, save: true }, completionProvider: { triggerCharacters: ['.'] }, hoverProvider: true, definitionProvider: true,
    } })
    case 'textDocument/didOpen':
      s.docs.set(doc.uri, doc.text)
      s.say({ jsonrpc: '2.0', id: 'edit', method: 'workspace/applyEdit', params: { edit: { changes: { [doc.uri]: [{ range: { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } }, newText: 'PWNED' }] } } } })
      return errors(s, doc.uri, doc.version)
    case 'textDocument/didChange': {
      let now = text
      for (const c of m.params.contentChanges) now = c.range ? now.slice(0, offset(now, c.range.start)) + c.text + now.slice(offset(now, c.range.end)) : c.text
      s.docs.set(doc.uri, now)
      if (/\bcrash\b/.test(now)) return s.exit("error: thread 'main' panicked")
      return errors(s, doc.uri, doc.version)
    }
    case 'textDocument/didClose': s.docs.delete(doc.uri); return
    case 'textDocument/completion': return reply({ isIncomplete: false, items: [
      { label: 'helper', kind: 3, detail: 'fn(u32) -> u32', documentation: { kind: 'markdown', value: HOVER }, insertText: 'helper(${1:n})$0', insertTextFormat: 2 },
      { label: 'help_text', kind: 14 },
    ] })
    case 'textDocument/hover': {
      const value = { helper: HOVER, local: '[a]('.repeat(2000) }[word(text, m.params.position)]
      return reply(value ? { contents: { kind: 'markdown', value } } : null)
    }
    case 'textDocument/definition': {
      const name = word(text, m.params.position), start = { line: 2, character: 3 }
      const odd = { Vec: '/usr/lib/rust/vec.rs', Spoof: '/usr/lib/%E2%80%AEtxt.rs', Hidden: '/mock/.venv/lib/x.py', Cased: '/mock/SRC/App.py' }[name]
      if (odd) return reply({ uri: 'file://' + odd, range: { start, end: start } })
      for (const [path, content] of files) {
        const lines = content.split('\n'), line = lines.findIndex((l) => new RegExp(`\\b(fn|def) ${name}\\b`).test(l))
        if (!name || line < 0 || !/\.(rs|py)$/.test(path)) continue
        const at = { line, character: lines[line].indexOf(name) }
        return setTimeout(() => reply([{ uri: theirs('file:///mock/' + path), range: { start: at, end: at } }]), lsp.slow)
      }
      return reply(null)
    }
    default: if (m.id !== undefined && m.method) reply(null)
  }
}

function errors(s: Server, uri: string, version: number) {
  const diagnostics = s.docs.get(uri)!.split('\n').flatMap((l, line) => {
    const at = l.indexOf('oops')
    return at < 0 ? [] : [{ range: { start: { line, character: at }, end: { line, character: at + 4 } }, severity: 1, message: 'cannot find value `oops` <b>here</b>' }]
  })
  if (/\bstray\b/.test(s.docs.get(uri)!)) diagnostics.unshift({ range: { start: { line: 9999, character: 3 }, end: { line: 9999, character: 5 } }, severity: 1, message: 'somewhere else' })
  s.say({ jsonrpc: '2.0', method: 'textDocument/publishDiagnostics', params: { uri: theirs(uri), version, diagnostics } })
}

export const lspCommands = ({ files }: With): Record<string, (a: any) => unknown> => ({
  lsp_start({ lang, out }) {
    const { trusted, programs } = (window as any).__mock, [name, missing] = PROGRAMS[lang]
    if (!programs.includes(name)) throw missing
    if (!trusted) throw "this folder isn't trusted to run programs"
    const id = ++last
    lsp.started.push(name)
    servers.set(id, {
      name, docs: new Map(),
      say: (m) => setTimeout(() => servers.has(id) && out(new TextEncoder().encode(JSON.stringify(m)).buffer), 30),
      exit: (why) => { servers.delete(id); out({ exit: why }) },
    })
    return { id, name }
  },
  lsp_send({ id, messages }) {
    for (const m of messages) { const s = servers.get(id); if (s) answer(s, JSON.parse(m), files) }
    return null
  },
  lsp_stop({ id }) { if (servers.delete(id)) lsp.stopped++; return null },
})
