// The light half of drawings: nothing here pulls in Excalidraw or React.

export type Raw = { elements: any[]; appState?: Record<string, unknown>; files?: Record<string, any> }

/** null: not a drawing Orbis can read, so it must not be written over. An empty file is an empty drawing. */
export function parseScene(text: string): Raw | null {
  if (!text.trim()) return { elements: [] }
  try {
    const v = JSON.parse(text)
    return Array.isArray(v?.elements) && v.elements.every((e: unknown) => e && typeof e === 'object') ? v : null
  } catch { return null }
}

/** Fonts come from the app itself: without this path Excalidraw fetches them from a CDN. */
export function loadExcalidraw() {
  Object.assign(window, { EXCALIDRAW_ASSET_PATH: new URL('/excalidraw/', location.href).href, EXCALIDRAW_EXPORT_SOURCE: 'orbis' })
  return import('./excalidraw')
}

/** The styles in style.css, each with its button and side bar colour for the picker. */
export const LOOKS = [['', 'Orbit', '#5A35C0', '#D9CCF5'], ['harbor', 'Harbor', '#F5AC45', '#12232A'], ['daylight', 'Daylight', '#1F4FD8', '#F1F4F8']] as const

const system = () => window.matchMedia('(prefers-color-scheme: dark)')
export const isDark = () => (document.documentElement.dataset.theme || (system().matches ? 'dark' : 'light')) === 'dark'

/** Calls `cb` when the app's theme may have changed. */
export function onTheme(cb: () => void): () => void {
  const seen = new MutationObserver(cb)
  seen.observe(document.documentElement, { attributeFilter: ['data-theme', 'data-look'] })
  const dark = system()
  dark.addEventListener('change', cb)
  return () => { seen.disconnect(); dark.removeEventListener('change', cb) }
}
