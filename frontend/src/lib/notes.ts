// Daily notes and templates: plain Markdown files, filled in here.
import * as api from './api'

export const today = () => new Date().toLocaleDateString('sv') // YYYY-MM-DD, local time

export const fill = (text: string, title: string) => text.replace(/\{\{\s*date\s*\}\}/g, today()).replace(/\{\{\s*title\s*\}\}/g, () => title)

export const templates = (cards: api.Card[]) => cards.filter((c) => /^templates\/.*\.md$/i.test(c.path))

/** A template's text. One that can't be read must not become an empty note. */
async function read(path: string): Promise<string> {
  const d = await api.openDoc(path)
  if (!d.text) throw `The template ${path} can’t be used. ${api.WHY[d.why ?? 'binary'].join(' ')}`
  return d.content
}

/** Today's note, made from templates/daily.md the first time. */
export async function daily(cards: api.Card[]): Promise<string> {
  const path = `notes/daily/${today()}.md`
  if (!cards.some((c) => c.path === path)) {
    const t = cards.find((c) => c.path.toLowerCase() === 'templates/daily.md')
    await api.createText(path, t ? fill(await read(t.path), today()) : `# ${today()}\n\n`)
  }
  return path
}

/** A new note from a template, named after it and the date, beside the other notes. */
export async function fromTemplate(cards: api.Card[], template: string, folder: string): Promise<string> {
  const base = template.slice(template.lastIndexOf('/') + 1, -3)
  const stem = `${folder ? folder + '/' : ''}${base} ${today()}`
  const have = new Set(cards.map((c) => c.path.toLowerCase()))
  let path = `${stem}.md`
  for (let i = 2; have.has(path.toLowerCase()); i++) path = `${stem}-${i}.md`
  await api.createText(path, fill(await read(template), `${base} ${today()}`))
  return path
}
