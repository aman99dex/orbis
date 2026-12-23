// Pasting and dropping: images are saved in the folder and linked, a URL over selected
// text makes a link.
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

export function inserting(path: string, onerror: (e: string) => void) {
  return EditorView.domEventHandlers({
    paste(e, v) {
      const files = images(e.clipboardData)
      // Office apps put a picture of the text beside the text; the text wins.
      if (files.length && !e.clipboardData!.getData('text/plain')) { e.preventDefault(); add(v, path, files, onerror); return true }
      const url = e.clipboardData?.getData('text/plain').trim() ?? '', { from, to, empty } = v.state.selection.main
      if (empty || !/^https?:\/\/\S+$/i.test(url)) return false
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
