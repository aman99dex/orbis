const ua = navigator.userAgent
export const os: 'windows' | 'mac' | 'linux' = /Windows/.test(ua) ? 'windows' : /Mac/.test(ua) ? 'mac' : 'linux'
export const fileManager = os === 'windows' ? 'File Explorer' : os === 'mac' ? 'Finder' : 'Files'
export const modKey = os === 'mac' ? '⌘' : 'Ctrl'
/** The app's shortcut key. On a Mac only ⌘: Ctrl+E, N and K belong to text editing there. */
export const isMod = (e: { ctrlKey: boolean; metaKey: boolean }, on = os) => (on === 'mac' ? e.metaKey : e.ctrlKey || e.metaKey)
/** Where files were dropped, in the page's pixels: Windows tells the screen's real ones, the others already the page's. */
export const dropPoint = (at: { x: number; y: number }, scale: number, on = os): [number, number] => (on === 'windows' ? [at.x / scale, at.y / scale] : [at.x, at.y])
/** Calls `cb` when the scaling changes, as it does when the window moves to another screen: the page keeps its size, so nothing else tells. */
export function onScale(cb: () => void): () => void {
  let now: MediaQueryList
  const watch = () => { now = matchMedia(`(resolution: ${devicePixelRatio}dppx)`); now.addEventListener('change', changed, { once: true }) }
  const changed = () => { watch(); cb() }
  watch()
  return () => now.removeEventListener('change', changed)
}
