// Running code, the pure part: what runs what, a typed command as words, and a note's code blocks.
// No imports from the app, so scripts/logic-parts/run.mjs can run it under plain Node.
import MarkdownIt from 'markdown-it'

/** `tries` are commands, best first: the first whose program is installed is used. */
export type Kind = { name: string; tries: string[] }

const node: Kind = { name: 'Node.js', tries: ['node {file}'] }
const python: Kind = { name: 'Python', tries: ['python3 {file}', 'python {file}', 'py {file}'] }
// RemoteSigned, not Bypass: a default Windows refuses every script, and one marked as downloaded stays refused.
const shellArgs = ' -ExecutionPolicy RemoteSigned -File {file}'
const powershell: Kind = { name: 'PowerShell', tries: [`pwsh${shellArgs}`, `powershell${shellArgs}`] }

/** Windows PowerShell 5.1 reads a script without a byte-order mark in the old Windows code page, where
 *  the last byte of a dash is a closing quote: what runs would not be what is shown. */
export const misread = (program: string, text: string) =>
  /^powershell(\.exe)?$/i.test(program) && !text.startsWith('\uFEFF') && /[^\x00-\x7f]/.test(text)

/** By file ending. `{file}` stands for the file. */
export const KINDS: Record<string, Kind> = {
  py: python,
  js: node, mjs: node, cjs: node, ts: node, mts: node, cts: node,
  rs: { name: 'Rust (cargo)', tries: ['cargo run'] },
  go: { name: 'Go', tries: ['go run {file}'] },
  rb: { name: 'Ruby', tries: ['ruby {file}'] },
  php: { name: 'PHP', tries: ['php {file}'] },
  lua: { name: 'Lua', tries: ['lua {file}'] },
  pl: { name: 'Perl', tries: ['perl {file}'] },
  r: { name: 'R', tries: ['Rscript {file}'] },
  jl: { name: 'Julia', tries: ['julia {file}'] },
  dart: { name: 'Dart', tries: ['dart {file}'] },
  java: { name: 'Java', tries: ['java {file}'] },
  sh: { name: 'Bash', tries: ['bash {file}'] },
  ps1: powershell,
}

export const endingOf = (path: string) => path.match(/\.([^./]+)$/)?.[1].toLowerCase() ?? ''
export const kindOf = (ending: string): Kind | null => (Object.hasOwn(KINDS, ending) ? KINDS[ending] : null)

// What a code block is called, where that differs from the file ending.
const CALLED: Record<string, string> = {
  python: 'py', python3: 'py', javascript: 'js', node: 'js', typescript: 'ts', golang: 'go', ruby: 'rb',
  perl: 'pl', julia: 'jl', bash: 'sh', powershell: 'ps1', pwsh: 'ps1',
}
/** The file ending a block of this language is run as, or null. A lone block is no cargo project. */
export function blockEnding(lang: string): string | null {
  const l = lang.toLowerCase(), e = Object.hasOwn(CALLED, l) ? CALLED[l] : l
  return e !== 'rs' && kindOf(e) ? e : null
}

/** A typed command as words. Quotes group; a backslash is just a backslash (Windows paths). No shell
 *  reads it, so `|`, `&&` and `$X` mean nothing. */
export function words(command: string): string[] {
  const out: string[] = []
  for (const m of command.matchAll(/(?:"[^"]*"?|'[^']*'?|[^\s"'])+/g)) out.push(m[0].replace(/"([^"]*)"?|'([^']*)'?/g, (_, a, b) => a ?? b))
  return out
}
export const fill = (command: string[], file: string) => command.map((w) => w.replaceAll('{file}', () => file))

/** The folder's Cargo project a .rs file is in: the words to add to `cargo run`, or null. */
export function cargoArgs(path: string, files: string[]): string[] | null {
  const have = new Set(files)
  const parts = path.split('/').slice(0, -1)
  for (let n = parts.length; n >= 0; n--) {
    const toml = [...parts.slice(0, n), 'Cargo.toml'].join('/')
    if (!have.has(toml)) continue
    // An example or a second program is run by its name, not the default one.
    const one = path.split('/').slice(n).join('/').match(/^(examples|src\/bin)\/([^/]+?)(?:\/main)?\.rs$/)
    return [...(n ? ['--manifest-path', `./${toml}`] : []), ...(one ? [one[1] === 'examples' ? '--example' : '--bin', one[2]] : [])]
  }
  return null
}

/** One code block of a note: the `nth` (from 0) of those with this language and this text. */
export type Block = { lang: string; code: string; nth: number; /** From 1, among those run the same way. */ no?: number }
export type Fence = Block & {
  /** Lines of the body: the opening fence, and the line after the closing one. */
  from: number; to: number
  /** What stands before the closing fence ("> " in a quote, spaces in a list); null if it was never closed. */
  prefix: string | null
  level: number
}

const md = new MarkdownIt()

/** The fenced blocks of a note's body (the text below its frontmatter). */
export function fences(body: string): Fence[] {
  const lines = body.split(/\r\n?|\n/), seen = new Map<string, number>(), numbered = new Map<string, number>(), out: Fence[] = []
  for (const t of md.parse(body, {})) {
    if (t.type !== 'fence' || !t.map) continue
    const [from, to] = t.map, lang = t.info.trim().split(/\s+/)[0], code = t.content
    const key = JSON.stringify([lang, code]), nth = seen.get(key) ?? 0
    seen.set(key, nth + 1)
    const as = blockEnding(lang) ?? '', no = (numbered.get(as) ?? 0) + 1
    numbered.set(as, no)
    const end = to - 1 > from ? /^([ \t>]*)(`{3,}|~{3,})[ \t]*$/.exec(lines[to - 1]) : null
    const closed = end && end[2][0] === t.markup[0] && end[2].length >= t.markup.length
    out.push({ lang, code, nth, no, from, to, prefix: closed ? end[1] : null, level: t.level })
  }
  return out
}

const MAX_KEPT = 100_000

/** `content` with `output` in an ```output block under `block`, in place of one already there.
 *  Null if the block isn't there as it ran, or is never closed. `bodyStart` is the frontmatter's length.
 *  `hide` blanks what the page doesn't show (comments), keeping the lines, so a block is never found there. */
export function keepOutput(content: string, bodyStart: number, block: Block, output: string, hide = (body: string) => body): string | null {
  const body = content.slice(bodyStart).replace(/^\uFEFF/, '')
  const all = fences(hide(body))
  const i = all.findIndex((f) => f.lang === block.lang && f.code === block.code && f.nth === block.nth)
  const f = all[i]
  if (!f || f.prefix === null) return null

  // Lines as markdown-it counts them: a lone \r ends one too.
  const lines = content.match(/[^\r\n]*(?:\r\n?|\n)|[^\r\n]+$/g) ?? []
  const above = content.slice(0, bodyStart).match(/\r\n?|\n/g)?.length ?? 0
  const eol = content.includes('\r\n') ? '\r\n' : '\n'
  // Windows' terminal puts an empty line before what a program prints.
  let text = output.replace(/\r/g, '').replace(/[ \t]+$/gm, '').replace(/^\n+|\n+$/g, '')
  if (text.length > MAX_KEPT) text = '… (the start is cut off)\n' + text.slice(-MAX_KEPT)
  // Longer than any run of backticks inside, so nothing in the output can close the block.
  const fence = '`'.repeat(Math.max(3, ...[...text.matchAll(/`+/g)].map((m) => m[0].length + 1)))
  const kept = [`${fence}output`, ...(text ? text.split('\n') : []), fence].map((l) => f.prefix + l + eol).join('')

  // The one directly below: only blank lines between, at the same depth.
  const next = all[i + 1]
  const blank = (l: string) => !l.replace(/[ \t>\r\n]/g, '')
  const old = next && next.lang === 'output' && next.level === f.level && lines.slice(above + f.to, above + next.from).every(blank) ? next : null
  const from = above + (old ? old.from : f.to), to = above + (old ? old.to : f.to)
  let head = lines.slice(0, from).join('')
  if (head && !/[\r\n]$/.test(head)) head += eol
  return head + kept + lines.slice(to).join('')
}
