// Updates: what src-tauri/src/update.rs does for the page.
import { Channel, isTauri } from '@tauri-apps/api/core'
import { call } from './api'

/** A newer version; `blocked` says why this copy can't install it itself. */
export type Ready = { version: string; blocked: string | null; downloaded: boolean }

/** False in a build without a signing key: then there is nothing about updates anywhere. */
export const offered = () => call<boolean>('update_offered')
export const check = () => call<Ready | null>('update_check')
export const download = (percent: (p: number) => void) =>
  call<null>('update_download', { progress: isTauri() ? new Channel<number>(percent) : percent })
/** Others running from the same program, which installing would close (Windows). */
export const others = () => call<number>('update_others')
/** Restarts Orbis, so it only comes back if it failed. Save what is typed first. */
export const install = () => call<null>('update_install')

export const PAGE = 'https://github.com/aman99dex/orbis/releases/latest'
