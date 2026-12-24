// Starting the person's programs. App.svelte does the work; anything else asks through here, and
// only ever from a click: nothing may call these because a file was opened.

export type Job = {
  /** The program and its arguments. No shell reads them, so nothing needs quoting. */
  words: string[]
  /** The tab's name. */
  title: string
  /** A short line shown beside the command. */
  note?: string
  /** Jobs of one slot share a tab: a new one takes the place of the last, once that has ended. */
  slot?: string
  env?: Record<string, string>
}
/** How a job ended, and what its terminal still shows of what it printed: the last 10,000 lines, and
 *  nothing from before it cleared the screen. */
export type Ended = { code: number; text: string }

/** The words as a person would type them. Only ever shown. */
export const typed = (words: string[]) => words.map((w) => (/\s|^$/.test(w) ? `"${w}"` : w)).join(' ')

type Host = { run: (job: Job) => Promise<Ended | null>; trust: (words?: string[]) => Promise<boolean>; fail: (e: unknown) => void }
let host: Host
export const serve = (h: Host) => (host = h)

/** Saves what is typed, asks for trust the first time in a folder, and runs the job in a terminal
 *  tab. Settles when it has ended; null if it never ran or its tab was closed. Errors are shown. */
export const run = (job: Job) => host.run(job)
/** For what starts programs without a terminal (git, a language server). Asks once per folder,
 *  showing the words about to run. */
export const trust = (words?: string[]) => host.trust(words)
/** Shows an error where every other one shows. */
export const fail = (e: unknown) => host.fail(e)
