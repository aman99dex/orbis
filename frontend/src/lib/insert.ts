// Pasting and dropping: images are saved in the folder and linked, a URL over selected
// text makes a link.
import { syntaxTree } from '@codemirror/language'
import { EditorView } from '@codemirror/view'
import { saveImage } from './api'

const MAX = 20 << 20

/** `to` as written in the note `from`. */
export function relativeLink(from: string, to: string): string {
  const dir = from.split('/').slice(0, -1), t = to.split('/')
  let i = 0
  while (i < dir.length && i < t.length - 1 && dir[i] === t[i]) i++
  return [...Array(dir.length - i).fill('..'), ...t.slice(i)].map(encodeURIComponent).join('/')
}

export function linkImages(v: EditorView, from: string, paths: string[]) {
  const text = paths.map((p) => `![](${relativeLink(from, p)})`).join('\n')
  v.dispatch(v.state.replaceSelection(text), { userEvent: 'input.paste', scrollIntoView: true })
}

async function add(v: EditorView, path: string, files: File[], onerror: (e: string) => void) {
  try {
    const paths = []
    for (const f of files) {
      if (f.size > MAX) throw `${f.name || 'That image'} is over 20 MB, too large to add`
      paths.push(await saveImage(new Uint8Array(await f.arrayBuffer())))
    }
    linkImages(v, path, paths)
  } catch (e) { onerror(String(e)) }
}

const images = (d: DataTransfer | null) => [...(d?.files ?? [])].filter((f) => f.type.startsWith('image/'))

const inCode = (v: EditorView) => {
  for (let n: { name: string; parent: any } | null = syntaxTree(v.state).resolveInner(v.state.selection.main.from, -1); n; n = n.parent)
    if (/^(FencedCode|CodeBlock|InlineCode)$/.test(n.name)) return true
  return false
}

// Web pages paste as Markdown. False leaves the paste to the editor, as plain text.
function pasteRich(e: ClipboardEvent, v: EditorView) {
  const data = e.clipboardData, html = data?.getData('text/html')
  if (!html || data!.types.includes('vscode-editor-data') || !/<(h[1-6]|a\s[^>]*href|ul|ol|table|blockquote|pre|strong|em|b|i|img|p)[\s>/]/i.test(html) || inCode(v)) return false
  e.preventDefault()
  const plain = data!.getData('text/plain')
  import('./paste').then((m) => m.toMarkdown(html), () => '').then((md) => {
    v.dispatch(v.state.replaceSelection(md || plain.replace(/\r\n?/g, '\n')), { userEvent: 'input.paste', scrollIntoView: true })
  })
  return true
}

export function inserting(path: string, onerror: (e: string) => void) {
  let asPlain = false // Ctrl/Cmd+Shift+V
  return EditorView.domEventHandlers({
    keydown(e) { asPlain = e.shiftKey && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'v'; return false },
    keyup() { asPlain = false; return false },
    paste(e, v) {
      const files = images(e.clipboardData)
      // Office apps put a picture of the text beside the text; the text wins.
      if (files.length && !e.clipboardData!.getData('text/plain')) { e.preventDefault(); add(v, path, files, onerror); return true }
      const url = e.clipboardData?.getData('text/plain').trim() ?? '', { from, to, empty } = v.state.selection.main
      if (empty || !/^https?:\/\/\S+$/i.test(url)) return !asPlain && pasteRich(e, v)
      const text = v.state.sliceDoc(from, to)
      if (/[\n[\]]/.test(text) || /^https?:/i.test(text)) return false
      e.preventDefault()
      const insert = `[${text}](${url.replace(/\(/g, '%28').replace(/\)/g, '%29')})`
      v.dispatch({ changes: { from, to, insert }, selection: { anchor: from + insert.length }, userEvent: 'input.paste' })
      return true
    },
    drop(e, v) {
      const files = images(e.dataTransfer)
      if (!files.length) return false
      e.preventDefault()
      const at = v.posAtCoords({ x: e.clientX, y: e.clientY })
      if (at !== null) v.dispatch({ selection: { anchor: at } })
      add(v, path, files, onerror)
      return true
    },
  })
}
