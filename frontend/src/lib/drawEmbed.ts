// `![[sketch.excalidraw]]` and `![](sketch.excalidraw)` in notes and slides: a picture of
// the drawing that opens it. It is an <img>, so nothing inside the SVG can run or load.
import * as api from './api'
import { findFile, resolvePath } from './changes'
import { isDark, loadExcalidraw, onTheme, parseScene } from './scene'

const live = new Map<HTMLAnchorElement, { path: string; paint: () => void }>()
let watching = false

// ponytail: pictures that left the page are dropped on the next change, not at once
function each(want: (path: string) => boolean) {
  for (const [a, d] of live) {
    if (!a.isConnected) live.delete(a)
    else if (want(d.path)) d.paint()
  }
}

async function paint(a: HTMLAnchorElement, path: string, alt: string) {
  try {
    const raw = parseScene((await api.openDoc(path)).content)
    if (!raw) throw new Error('not a drawing')
    const lib = await loadExcalidraw()
    const svg = await lib.toSVG(lib.toScene(raw), { exportWithDarkMode: isDark() })
    const img = Object.assign(document.createElement('img'), { src: 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(svg), alt })
    a.replaceChildren(img)
  } catch (e) {
    console.warn(path, e)
    a.textContent = `${alt} (can't show this drawing)`
  }
}

export function drawEmbeds(el: HTMLElement, from: string) {
  for (const img of el.querySelectorAll('img')) {
    const embed = img.dataset.embed, src = img.getAttribute('src') ?? ''
    if (!/\.excalidraw$/i.test(embed ?? src.split(/[?#]/)[0])) continue
    const alt = img.alt || embed || src
    const a = document.createElement('a')
    a.className = 'drawing'
    a.textContent = alt
    if (img.width && img.hasAttribute('width')) a.style.width = `${img.getAttribute('width')}px`
    // The reader opens it; elsewhere the click must not navigate the app window.
    a.addEventListener('click', (e) => e.preventDefault())
    img.replaceWith(a)
    const find = embed ? api.cards().then((files) => findFile(files, from, embed)) : Promise.resolve(resolvePath(from, src))
    find.then((path) => {
      if (!path) { a.textContent = `${alt} (no such drawing)`; return }
      a.href = '/' + path.split('/').map(encodeURIComponent).join('/')
      const draw = () => void paint(a, path, alt)
      live.set(a, { path, paint: draw })
      draw()
    })
  }
  if (watching || !el.querySelector('a.drawing')) return
  watching = true
  api.onVaultChanged((paths) => each((p) => !paths.length || paths.includes(p)))
  onTheme(() => each(() => true))
}
