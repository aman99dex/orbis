// The project's own scripts, and the local sites they serve.
import { writable } from 'svelte/store'

export type Script = { folder: string; tool: string; name: string; says: string; words: string[] }

/** A local address as the preview takes it, or null: only this computer, and always with a port. */
export function localAddress(text: string): string | null {
  const t = text.trim()
  const m = (t.includes('://') ? t : `http://${t}`).match(/^(https?):\/\/(localhost|127\.0\.0\.1|\[::1\]):(\d{1,5})([/?#]\S*)?$/i)
  if (!m || +m[3] < 1 || +m[3] > 65535) return null
  // The security policy has no way to name [::1]; localhost reaches the same server.
  const url = new URL(`${m[1]}://${m[2] === '[::1]' ? 'localhost' : m[2]}:${m[3]}${m[4] ?? ''}`)
  // Never Orbis itself, whose development build lives on localhost.
  return url.origin === globalThis.location?.origin ? null : url.href
}

/** The slots of the scripts running now, kept while other things are looked at. */
export const running = writable<string[]>([])

/** Text from a project's files, with what can't be seen or turns text around shown as a mark. */
export const shown = (text: string) => text.replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu, '\uFFFD')

/** The last local addresses a terminal printed, newest first. Only ever offered, never opened. */
export const printed = writable<string[]>([])
/** The address being previewed, kept while other things are looked at. */
export const previewing = writable('')

const PRINTED = /https?:\/\/(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]):\d{1,5}(?:\/[^\s'"<>()]{0,300})?(?=[\s'"<>().,;\]])/gi

/** Watches one terminal's output for local addresses. */
export function listener() {
  const decoder = new TextDecoder()
  let tail = '' // an address may come in two pieces
  return (bytes: Uint8Array) => {
    const raw = tail + decoder.decode(bytes, { stream: true })
    tail = raw.slice(-200)
    // Colours go (vite colours the port); any other control sequence stands for a gap.
    const clean = raw.replace(/\x1b\[[\d;]*m/g, '').replace(/\x1b(\][^\x07\x1b]*(\x07|\x1b\\)|\[[0-?]*[ -/]*[@-~])/g, ' ')
    for (const [found] of clean.matchAll(PRINTED)) {
      // "Serving on 0.0.0.0" is reached as localhost.
      const address = localAddress(found.replace(/[.,;\]]+$/, '').replace(/\/\/(0\.0\.0\.0|\[::\])/, '//localhost'))
      if (address) printed.update((all) => (all.includes(address) ? all : [address, ...all].slice(0, 3)))
    }
  }
}
