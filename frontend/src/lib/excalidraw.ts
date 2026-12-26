// The Excalidraw (React) half. Only ever loaded with a dynamic import, see scene.ts.
import { createElement } from 'react'
import { createRoot } from 'react-dom/client'
import {
  CaptureUpdateAction, Excalidraw, MainMenu, convertToExcalidrawElements, exportToBlob, exportToSvg,
  hashElementsVersion, restore, serializeAsJSON,
} from '@excalidraw/excalidraw'
import '@excalidraw/excalidraw/index.css'
import type { Raw } from './scene'

// untyped: hoisting leaves two copies of React's types, which don't match each other
const h = createElement as (type: any, props?: any, ...children: any[]) => any

export type Scene = { elements: any[]; appState: any; files: Record<string, any> }

/** A file's JSON as full elements. Throws if it has shapes and none of them can be drawn. */
export function toScene(raw: Raw, local: readonly any[] | null = null): Scene {
  let elements = raw.elements.filter((e) => !e.isDeleted)
  const wanted = elements.length
  // Excalidraw always writes a seed; an element without one is the short form agents write.
  const short = elements.filter((e) => e.seed === undefined)
  if (short.length) {
    const made: any[] = convertToExcalidrawElements(short, { regenerateIds: false })
    elements = short.length === wanted ? made : [...elements.filter((e) => e.seed !== undefined), ...made]
  }
  // Only pictures stored in the file itself: anything else would be fetched from somewhere.
  const files = Object.fromEntries(Object.entries(raw.files ?? {}).filter(([, f]) => String(f?.dataURL).startsWith('data:image/')))
  const s = restore({ elements, appState: raw.appState, files } as any, null, local as any, { repairBindings: true })
  if (wanted && !s.elements.length) throw new Error('no shapes to show')
  return { elements: s.elements as any[], appState: s.appState, files: s.files }
}

/** The standard .excalidraw file. */
export const toJSON = (s: Scene) => serializeAsJSON(s.elements as any, s.appState, s.files, 'local')

/** What the drawing says, ignoring version counters and where the view is: equal means nothing to save. */
export function signature({ elements, appState: a }: Scene): string {
  const skip = new Set(['version', 'versionNonce', 'updated', 'index'])
  return JSON.stringify(
    [elements.filter((e) => !e.isDeleted), a.viewBackgroundColor, !!a.gridModeEnabled, a.gridSize, a.gridStep],
    (k, v) => (skip.has(k) ? undefined : v),
  )
}

const padded = (s: Scene, extra = {}) => ({
  elements: s.elements.filter((e) => !e.isDeleted), files: s.files, exportPadding: 16,
  appState: { ...s.appState, exportWithDarkMode: false, exportBackground: true, ...extra },
})
export const toSVG = async (s: Scene, extra = {}) => new XMLSerializer().serializeToString(await exportToSvg(padded(s, extra) as any))
export const toPNG = (s: Scene) => exportToBlob({ ...padded(s), mimeType: 'image/png' } as any)

export function mount(host: HTMLElement, initial: Scene, opts: { dark: boolean; focus: boolean; menu: [string, () => void][]; onChange: () => void; onLink: (url: string) => void }) {
  let api: any = null
  let dark = opts.dark
  const root = createRoot(host)
  const item = MainMenu.DefaultItems
  const draw = () => root.render(h(Excalidraw, {
    excalidrawAPI: (a: any) => (api = a),
    initialData: { ...initial, scrollToContent: true },
    theme: dark ? 'dark' : 'light',
    autoFocus: opts.focus,
    aiEnabled: false,
    validateEmbeddable: false, // no web pages inside a drawing: the app stays offline
    onChange: opts.onChange,
    onLinkOpen: (el: any, e: Event) => { e.preventDefault(); opts.onLink(el.link) },
    UIOptions: { canvasActions: { loadScene: false, saveToActiveFile: false, saveAsImage: false, export: false, toggleTheme: false } },
  }, h(MainMenu, null, h(item.SearchMenu), h(item.ClearCanvas), h(MainMenu.Separator),
    ...opts.menu.map(([label, run]) => h(MainMenu.Item, { key: label, onSelect: run }, label)), h(MainMenu.Separator), h(item.ChangeCanvasBackground))))
  draw()
  return {
    scene: (): Scene | null => api && { elements: api.getSceneElements(), appState: api.getAppState(), files: api.getFiles() },
    stamp: (): string => {
      if (!api) return ''
      const a = api.getAppState()
      return `${hashElementsVersion(api.getSceneElements())} ${a.viewBackgroundColor} ${a.gridModeEnabled} ${a.gridSize} ${a.gridStep}`
    },
    /** Replaces the drawing with what the file now holds; `undoable` lets Ctrl+Z bring the old one back. */
    load(raw: Raw, undoable: boolean) {
      const s = toScene(raw, api.getSceneElementsIncludingDeleted())
      api.addFiles(Object.values(s.files))
      api.updateScene({
        elements: s.elements,
        appState: { viewBackgroundColor: s.appState.viewBackgroundColor },
        captureUpdate: undoable ? CaptureUpdateAction.IMMEDIATELY : CaptureUpdateAction.NEVER,
      })
    },
    theme(d: boolean) { dark = d; draw() },
    refresh: () => api?.refresh(),
    unmount() { queueMicrotask(() => root.unmount()) },
  }
}
