// A view is a small JSON file in the folder it shows, so it syncs and an agent can write one.
import * as api from './api'

export type View = {
  view: 'table' | 'board' | 'calendar'
  /** "" is the whole vault; left out, the folder the file is in. */
  folder?: string
  /** Table columns; left out, the properties found. */
  columns?: string[]
  /** Board: the property that makes the columns, and their order. */
  group?: string
  order?: string[]
  /** Calendar: the date property. */
  date?: string
  sort?: { by: string; desc?: boolean }
  filter?: string
}
export const isView = (path: string) => /\.view\.json$/i.test(path)

/** Opens (making it the first time) the table, board or calendar of a folder. */
export async function makeView(kind: View['view'], folder: string): Promise<string> {
  const word = kind[0].toUpperCase() + kind.slice(1)
  const path = folder ? `${folder}/${word}.view.json` : `All notes ${kind}.view.json`
  const view: View = { view: kind, ...(folder ? {} : { folder: '' }), ...(kind === 'board' ? { group: 'status', order: ['todo', 'doing', 'done'] } : {}) }
  await api.createText(path, JSON.stringify(view, null, 2) + '\n')
  return path
}
