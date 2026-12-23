const ua = navigator.userAgent
export const os: 'windows' | 'mac' | 'linux' = /Windows/.test(ua) ? 'windows' : /Mac/.test(ua) ? 'mac' : 'linux'
export const fileManager = os === 'windows' ? 'File Explorer' : os === 'mac' ? 'Finder' : 'Files'
export const modKey = os === 'mac' ? '⌘' : 'Ctrl'
/** The app's shortcut key. On a Mac only ⌘: Ctrl+E, N and K belong to text editing there. */
export const isMod = (e: { ctrlKey: boolean; metaKey: boolean }, on = os) => (on === 'mac' ? e.metaKey : e.ctrlKey || e.metaKey)
