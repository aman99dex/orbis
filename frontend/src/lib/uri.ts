// Files as a language server names them. `root` is the open folder as the system writes it.

const onWindows = (root: string) => /^([a-z]:|\\\\)/i.test(root)
/** With forward slashes, no long-path prefix and a small drive letter, however it was written. */
function plain(full: string, windows: boolean) {
  if (!windows) return full
  return full.replace(/\\/g, '/').replace(/^\/\/\?\/UNC\//i, '//').replace(/^\/\/\?\//, '').replace(/^[A-Z]:/, (d) => d.toLowerCase())
}

/** The address of a file of the folder, or of the folder itself. */
export function toUri(root: string, path = ''): string {
  const base = plain(root, onWindows(root)).replace(/\/+$/, ''), full = path ? `${base}/${path}` : base
  const whole = full.startsWith('//') ? full.slice(2) : '/' + full.replace(/^\//, '')
  return 'file://' + whole.split('/').map(encodeURIComponent).join('/')
}

/** The full path at an address, or null if it is no file. */
function file(uri: string, windows: boolean): string | null {
  try {
    const u = new URL(uri), full = decodeURIComponent(u.pathname)
    if (u.protocol !== 'file:' || full.includes('\0')) return null
    return windows ? plain(u.host ? `//${u.host}${full}` : full.replace(/^\/(?=[a-z]:)/i, ''), true) : full
  } catch { return null }
}

/** Where an address leads: a path inside the folder, or the full one of a file outside it. Null if it is no file. */
export function locate(root: string, uri: string): { inside: boolean; path: string } | null {
  const windows = onWindows(root), full = file(uri, windows)
  if (!full || full.split('/').includes('..')) return null
  const base = file(toUri(root), windows) + '/', start = full.slice(0, base.length)
  // Windows takes C:\Work and c:\work for the same folder.
  if (windows ? start.toLowerCase() === base.toLowerCase() : start === base) return { inside: true, path: full.slice(base.length) }
  return { inside: false, path: windows ? full.replace(/\//g, '\\') : full }
}
