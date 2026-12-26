// The git commands for the browser mock: a pretend repository over the mock's files.
// `window.__mock.git` is its state; checks change it to play the odd cases.
import type { With } from './mock'

type Snap = Map<string, string>
type MockGit = {
  installed: boolean; repo: boolean; part: boolean; busy: string | null; branch: string | null; branches: Map<string, Snap>; commits: string[]
  /** Overrides for single files, by path. */
  as: Record<string, object>
  /** What git says instead of doing the next commit or switch; how long it takes. */
  refuse: string; wait: number; stop: () => void; calls: string[]
  /** A folder further up that holds the repository. */
  above: string | null
}
const git: MockGit = { installed: true, repo: false, part: false, busy: null, branch: 'main', branches: new Map(), commits: [], as: {}, refuse: '', wait: 0, stop: () => {}, calls: [], above: null }

export const gitCommands = ({ files, write, emit }: With): Record<string, (a: any) => unknown> => {
  const mock = (window as any).__mock
  mock.git = git
  const head = (): Snap => git.branches.get(git.branch ?? 'main') ?? new Map()
  const runs = (what: string) => {
    if (!mock.trusted) throw "this folder isn't trusted to run programs"
    git.calls.push(what)
  }
  const refused = async () => {
    if (git.wait) await new Promise<void>((r, no) => { setTimeout(r, git.wait); git.stop = () => no('Stopped. Nothing was committed.') })
    const why = git.refuse
    git.refuse = ''
    if (why) throw why
  }
  const list = () => {
    const h = head(), out: Record<string, unknown>[] = []
    for (const p of new Set([...h.keys(), ...files.keys()])) {
      if (h.get(p) === files.get(p) && !git.as[p]) continue
      out.push({ path: p, from: null, kind: !h.has(p) ? 'new' : !files.has(p) ? 'removed' : 'changed', staged: 'no', why: null, mode: null, ...git.as[p] })
    }
    return out.sort((a, b) => (String(a.path) < String(b.path) ? -1 : 1))
  }
  const side = (s?: string) => (s === undefined ? { kind: 'none', text: '', size: 0 } : { kind: s.startsWith('\xff\xfe') ? 'utf16' : s.includes('\0') ? 'binary' : 'text', text: s.includes('\0') ? '' : s, size: s.length })
  return {
    git_here: () => ({ here: git.repo, above: git.above }),
    git_stop: () => { runs('stop'); git.stop(); return null },
    git_state: () => {
      runs('state')
      if (!git.installed || !git.repo) return { installed: git.installed, repo: false, part: false, branch: null, head: null, branches: [], busy: null, files: [], more: 0 }
      return { installed: true, repo: true, part: git.part, branch: git.branch, head: git.commits.length ? 'abc1234' : null, branches: [...git.branches.keys()], busy: git.busy, files: list(), more: 0 }
    },
    git_compare: ({ path, from }) => { runs('compare'); return { old: side(head().get(from ?? path)), new: side(files.get(path)) } },
    git_init: () => { runs('init'); git.repo = true; return null },
    git_commit: async ({ paths, message }) => {
      runs('commit')
      await refused()
      const next = new Map(head())
      for (const p of paths) { if (files.has(p)) next.set(p, files.get(p)!); else next.delete(p); delete git.as[p] }
      git.branches.set(git.branch!, next)
      git.commits.push(`${message}: ${paths.join(', ')}`)
      emit([])
      return 'abc1234'
    },
    git_switch: async ({ name, new: isNew }) => {
      runs('switch')
      await refused()
      if (isNew) git.branches.set(name, new Map(head()))
      else {
        const from = head(), to = git.branches.get(name)!
        for (const p of new Set([...from.keys(), ...to.keys()])) if (from.get(p) !== to.get(p)) { if (to.has(p)) write(p, to.get(p)!); else files.delete(p) }
      }
      git.branch = name
      emit([])
      return ''
    },
  }
}
