// Updates for the browser mock. localStorage 'orbis-mock-update' says what there is to find:
// { version, blocked?, offline?, broken?, others?, refused?, capture? }. Without it updates aren't offered, as in a build
// without a key. `window.__updates` lists what was asked, with the files as they were then.
import type { With } from './mock'

// The version whose file is here, as update.rs keeps it. Out here: mock.ts builds the table for each call.
let downloaded = ''

export const updateCommands = ({ files }: With): Record<string, (a: any) => unknown> => {
  const there = () => JSON.parse(localStorage.getItem('orbis-mock-update') || 'null')
  const note = (cmd: string) => ((window as any).__updates ??= []).push({ cmd, files: Object.fromEntries(files) })
  return {
    update_offered: () => !!there(),
    update_check: () => {
      note('check')
      const t = there()
      if (t.offline) throw 'no network'
      return t.version ? { version: t.version, blocked: t.blocked ?? null, downloaded: downloaded === t.version } : null
    },
    update_download: async ({ progress }) => {
      note('download')
      progress(40)
      await new Promise((r) => setTimeout(r, 1500))
      if (there().broken) throw 'the signature does not match'
      downloaded = there().version
      return null
    },
    update_others: () => there().others ?? 0,
    // The real one restarts the app, so no answer comes unless the installer can't be started.
    update_install: () => {
      note('install')
      if (there().capture) throw 'Close quick capture, then try again.'
      if (there().refused) throw 'Windows refused to start the installer'
      return new Promise(() => {})
    },
  }
}
