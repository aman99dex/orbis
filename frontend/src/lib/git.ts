// Git for the open folder: src-tauri/src/git.rs. Everything but `here` starts git, so it only
// works in a folder the person trusts.
import { writable } from 'svelte/store'
import { call } from './api'

export type GitFile = {
  path: string; from: string | null; kind: 'new' | 'changed' | 'removed' | 'renamed'
  staged: 'no' | 'yes' | 'part'
  /** Why it can't be committed from here. */
  why: string | null
  /** What changed besides the text. */
  mode: string | null
}
export type Repo = {
  installed: boolean; repo: boolean
  /** The open folder is only a part of the repository. */
  part: boolean
  branch: string | null; head: string | null; branches: string[]; busy: string | null
  files: GitFile[]; more: number
}
export type Side = { kind: 'none' | 'text' | 'odd' | 'utf16' | 'binary' | 'big'; text: string; size: number }

/** Whether the folder is in a repository, so whether the sidebar offers Git. */
export const here = writable(false)
/** The folder further up whose repository this folder is in, if it has none of its own. */
export const above = writable('')
export const lookHere = () => call<{ here: boolean; above: string | null }>('git_here').then((r) => { here.set(r.here); above.set(r.above ?? '') }, () => {})

export const state = () => call<Repo>('git_state')
export const compare = (f: GitFile) => call<{ old: Side; new: Side }>('git_compare', { path: f.path, from: f.from })
/** The short id of the new commit. */
export const commit = (paths: string[], message: string) => call<string>('git_commit', { paths, message })
/** Git's warning about commits left on no branch, or ''. */
export const goTo = (name: string, isNew: boolean) => call<string>('git_switch', { name, new: isNew })
/** Ends the commit or switch that is running; that one then says how things are. */
export const stop = () => call<null>('git_stop')
export const init = () => call<null>('git_init')
