// Starting the person's programs. App.svelte does the work; anything else asks through here, and
// only ever from a click: nothing may call these because a file was opened.

export type Job = {
  /** The program and its arguments. No shell reads them, so nothing needs quoting. */
  words: string[]
  /** The tab's name. */
  title: string
  /** Jobs of one slot share a tab: a new one takes the place of the last, once that has ended. */
  slot?: string
  env?: Record<string, string>
}
/** How a job ended, and all it printed. */
export type Ended = { code: number; text: string }

type Host = { run: (job: Job) => Promise<Ended | null>; trust: () => Promise<boolean> }
let host: Host
export const serve = (h: Host) => (host = h)

/** Saves what is typed, asks for trust the first time in a folder, and runs the job in a terminal
 *  tab. Settles when it has ended; null if it never ran or its tab was closed. Errors are shown. */
export const run = (job: Job) => host.run(job)
/** For what starts programs without a terminal (git, a language server). Asks once per folder. */
export const trust = () => host.trust()
