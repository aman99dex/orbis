// Properties are the frontmatter keys of a note that aren't its card.
import type { Value } from './api'

export const CARD_KEYS = ['title', 'summary', 'tags', 'project', 'links', 'created_by', 'session']
export type Kind = 'text' | 'number' | 'checkbox' | 'date' | 'list'
export const KINDS: Kind[] = ['text', 'number', 'checkbox', 'date', 'list']

export function kindOf(v: unknown): Kind {
  if (typeof v === 'boolean') return 'checkbox'
  if (typeof v === 'number') return 'number'
  if (Array.isArray(v)) return 'list'
  return typeof v === 'string' && /^\d{4}-\d\d-\d\d$/.test(v) ? 'date' : 'text'
}

export const show = (v: unknown): string =>
  v === undefined || v === null ? '' : Array.isArray(v) ? v.join(', ') : typeof v === 'object' ? JSON.stringify(v) : String(v)

/** The value typed into a field, as the kind the field is; null removes the property. */
export function parse(kind: Kind, typed: string): Value | null {
  const t = typed.trim()
  if (kind === 'list') return t ? t.split(',').map((s) => s.trim()).filter(Boolean) : []
  if (!t) return null
  return kind === 'number' && Number.isFinite(Number(t)) ? Number(t) : t
}
