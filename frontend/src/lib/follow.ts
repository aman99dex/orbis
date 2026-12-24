// Where a link in a note leads: the web, a [[note]] by name, or a file in the vault.
import { resolvePath } from './changes'

export type Follow = { open: (p: string) => void; wiki: (name: string) => void; external: (url: string) => void }

export function follow(from: string, href: string, to: Follow) {
  if (/^https?:/i.test(href)) return to.external(href)
  if (href.startsWith('orbis-wiki:')) return to.wiki(decodeURIComponent(href.slice(11).split('#')[0]))
  const p = resolvePath(from, href)
  if (p && p !== from) to.open(p)
}
