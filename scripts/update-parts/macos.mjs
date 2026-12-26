// The macOS app through System Events, as a screen reader and a keyboard use it: WKWebView has no driver for other
// people's apps. GitHub's machines let osascript do this; at home, allow your terminal under Accessibility.
import { execFileSync } from 'node:child_process'
import { readdirSync, rmSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { tmpdir } from 'node:os'
import { until, windows } from './util.mjs'

// Runs inside osascript. `find` walks the window; every element is [role, title, value, description, itself].
export const JXA = `
const se = Application('System Events')
// A value can be a reference to another element, and turning that into words ends the script.
const words = (v) => typeof v === 'string' ? v : ''
function walk(el, seen) {
  let kids, roles
  try { kids = el.uiElements; roles = kids.role() } catch (e) { return }
  const all = (p) => { try { return kids[p]() } catch (e) { return [] } }
  const titles = all('title'), values = all('value'), about = all('description')
  for (let i = 0; i < roles.length; i++) {
    const e = [roles[i], words(titles[i]), words(values[i]), words(about[i]), kids[i]]
    if (seen(e) || walk(kids[i], seen)) return true
  }
}
function run(argv) {
  const [pid, op, a, b] = JSON.parse(argv[0]), app = se.processes.whose({ unixId: pid })[0]
  const find = (test) => { let hit; walk(app.windows[0], (e) => test(e) && (hit = e, true)); return hit }
  const button = (t) => find((e) => e[0] === 'AXButton' && (e[1].trim() === t || e[3].trim() === t))
  const named = (e, t) => !['AXTextArea', 'AXTextField', 'AXComboBox'].includes(e[0]) && e.slice(1, 4).some((s) => s.includes(t))
  const front = () => { app.frontmost = true; for (let i = 0; i < 50 && !app.frontmost(); i++) delay(0.1) }
  const area = (t) => find((e) => ['AXTextArea', 'AXTextField', 'AXComboBox'].includes(e[0]) && e.slice(1, 4).some((s) => s.includes(t)))
  if (op === 'texts') { const out = []; walk(app.windows[0], (e) => { out.push(...e.slice(1, 4)); return false }); return JSON.stringify([...new Set(out)].filter(Boolean).join(' ')) }
  if (op === 'has') return JSON.stringify(!!find((e) => named(e, a)))
  if (op === 'area') return JSON.stringify(!!area(a))
  if (op === 'button') return JSON.stringify(!!button(a))
  if (op === 'press') { // finding it takes seconds, so a second press doesn't look again
    const e = button(a), press = () => e[4].actions.byName('AXPress').perform()
    if (e) press()
    if (e && b) { delay(2); try { press() } catch (gone) {} }
    return JSON.stringify(!!e)
  }
  if (op === 'key') { front(); const how = a.using ? [{ using: a.using }] : []; a.code === undefined ? se.keystroke(a.text, ...how) : se.keyCode(a.code, ...how); return 'true' }
  if (op === 'type') { // at the end of the text area that says a.within, then a.press at once
    const to = area(a.within), then = a.press && button(a.press)
    if (!to || (a.press && !then)) return 'false'
    front(); to[4].focused = true; delay(0.3)
    if (a.end) se.keyCode(125, { using: 'command down' })
    se.keystroke(a.text)
    if (a.enter) se.keyCode(36)
    if (then) then[4].actions.byName('AXPress').perform()
    return 'true'
  }
}`

export default ({ product, exe }) => {
  const bundle = exe ?? `/Applications/${product}.app`
  const inside = join(bundle, 'Contents/MacOS')
  const running = () => windows(execFileSync('ps', ['-axo', 'pid=,command=']).toString(), (_, c) => c.startsWith(inside + '/'))
  function tell(op, a, b) {
    const [p] = running()
    if (!p) throw new Error('Orbis is not running')
    return JSON.parse(execFileSync('osascript', ['-l', 'JavaScript', '-e', JXA, JSON.stringify([p.id, op, a, b])], { timeout: 60000 }).toString())
  }
  const must = async (what, op, a, ms = 30000) => { if (!(await until(() => tell(op, a), ms))) throw new Error(`${what}: nothing found`) }
  const self = {
    ext: '.app.tar.gz',
    line: () => tell('texts'),
    all: () => tell('texts'),
    press: (t) => must(`button ${t}`, 'press', t),
    pressTwice: async (t) => tell('press', t, true),
    async palette(words, label) {
      tell('key', { text: 'k', using: 'command down' })
      await must('the palette', 'area', 'Search files and commands')
      tell('key', { text: words }); await must(`the palette lists ${label}`, 'has', label); tell('key', { code: 36 })
    },
    async edit(text) {
      await until(() => tell('area', text) || tell('button', 'Edit'), 30000)
      if (!tell('area', text)) await self.press('Edit')
      await must('the editor', 'area', text)
    },
    typeAndPress: (text, t) => must('typing', 'type', { within: 'First line.', text, press: t, end: true }),
    async terminal(command) {
      tell('key', { code: 50, using: 'control down' })
      await must('the terminal', 'type', { within: 'Terminal input', text: command, enter: true })
    },
    install(file) { rmSync(bundle, { recursive: true, force: true }); execFileSync('tar', ['-xzf', file, '-C', dirname(bundle)]) },
    version: () => execFileSync('plutil', ['-extract', 'CFBundleShortVersionString', 'raw', join(bundle, 'Contents/Info.plist')]).toString().trim(),
    running,
    async start(root) { execFileSync('open', ['-n', bundle, '--args', '-root', root]); await self.attach() },
    async attach() { if (!(await until(() => running().length === 1 && tell('has', 'Home'), 90000))) throw new Error('the window did not open') },
    shot: async (file) => execFileSync('screencapture', ['-x', file]),
    // Also that macOS still takes the app for whole.
    leftovers: () => { execFileSync('codesign', ['--verify', '--deep', '--strict', bundle]); return [tmpdir(), dirname(bundle)].flatMap((d) => readdirSync(d)).filter((n) => n.startsWith('tauri_') || n.includes('(previous version)')).join(', ') },
    close: () => {},
  }
  return self
}
