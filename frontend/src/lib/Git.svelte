<script module lang="ts">
  import { SvelteMap } from 'svelte/reactivity'
  // Kept while you look at a file and come back; a commit may outlast the pane.
  const kept = $state({ message: '', busy: '', slow: false, stopping: false, error: '', notice: '' })
  const picks = new SvelteMap<string, boolean>()
  /** A commit or a switch is going on, seen or not. */
  export const gitBusy = () => !!kept.busy
</script>

<script lang="ts">
  import { onMount, tick } from 'svelte'
  import * as api from './api'
  import * as git from './git'
  import { above } from './git'
  import GitDiff from './GitDiff.svelte'
  import { seenName } from './gitRows'
  import Icon from './Icon.svelte'
  import { trust } from './jobs'
  import { menu } from './menu'
  import { isMod, modKey } from './platform'

  /** `saveTyped` puts on disk what is typed beside this pane, before a commit or a switch; false if it couldn't. */
  let { onopen, saveTyped = async () => true }: { onopen: (path: string) => void; saveTyped?: () => Promise<boolean> } = $props()

  // Git runs what a repository's settings name, so nothing starts before the person trusts the folder.
  let trusted = $state<boolean | null>(null)
  let repo = $state.raw<git.Repo | null>(null)
  let unread = $state('') // why the list couldn't be read
  let chosen = $state('')
  let width = $state(1000)
  let picking = $state(false)
  let naming = $state(false)
  let name = $state('')
  let pane = $state<HTMLElement>()

  let loading = false, again = false
  async function load() {
    if (!trusted) return
    if (loading) { again = true; return }
    loading = true
    do {
      again = false
      try {
        repo = await git.state()
        unread = ''
        git.here.set(repo.repo)
      } catch (e) { repo = null; unread = String(e) }
    } while (again)
    loading = false
  }
  onMount(() => {
    git.lookHere()
    api.trusted().then((yes) => { trusted = yes; load() }, (e) => { trusted = false; kept.error = String(e) })
    const off = api.onVaultChanged(load)
    // Cleared on the way out, so what a commit says after that waits for the person's return.
    return () => { off(); kept.error = kept.notice = '' }
  })
  async function ask() {
    if (await trust()) { trusted = true; await load() }
  }

  const files = $derived(repo?.files ?? [])
  const narrow = $derived(width < 620)
  const shown = $derived(files.find((f) => f.path === chosen) ?? (narrow ? undefined : files[0]))
  // Something staged already is the person's own choice, so only that starts out ticked.
  const staged = $derived(files.some((f) => f.staged !== 'no' && !f.why))
  // Once the person has chosen, the choice is theirs: a file that shows up later is not in it.
  const ticked = (f: git.GitFile) => !f.why && (picks.size ? !!picks.get(f.path) : staged ? f.staged !== 'no' : true)
  function pick(some: git.GitFile[], on: boolean) {
    const now = files.map((f) => [f.path, ticked(f)] as const)
    for (const [path, yes] of now) picks.set(path, yes)
    for (const f of some) picks.set(f.path, on)
  }
  const able = $derived(files.filter((f) => !f.why))
  const picked = $derived(files.filter(ticked))
  const conflict = (f: git.GitFile) => !!f.why?.includes('conflict')
  const count = (n: number) => `${n} ${n === 1 ? 'file' : 'files'}`

  /** The keyboard goes to the first of these there is, unless the person has put it somewhere else meanwhile. */
  async function focus(...to: string[]) {
    await tick()
    const at = document.activeElement
    if (at && at !== document.body && !at.matches(':disabled')) return
    for (const sel of to) {
      const el = pane?.querySelector<HTMLElement>(`${sel}:enabled`)
      if (el) return el.focus()
    }
  }
  /** One thing at a time; what went wrong is shown, git's own words under ours. */
  async function act(what: string, f: () => Promise<string>, ...then: string[]) {
    if (kept.busy) return
    kept.busy = what
    kept.error = kept.notice = ''
    const t = setTimeout(() => (kept.slow = true), 4000)
    try { kept.notice = await f() } catch (e) { kept.error = String(e) }
    clearTimeout(t)
    kept.slow = kept.stopping = false
    kept.busy = ''
    await load()
    await focus(...then)
  }
  const saved = async () => { if (!(await saveTyped())) throw 'What you typed beside this couldn’t be saved, so nothing was done.' }
  const stop = () => { kept.stopping = true; git.stop().catch((e) => { kept.stopping = false; kept.error = String(e) }) }
  const commit = () => repo?.branch && !repo.busy && picked.length && kept.message.trim() && act('Committing…', async () => {
    const paths = picked.map((f) => f.path), n = paths.length
    pick([], false)
    await saved()
    const id = await git.commit(paths, kept.message.trim())
    kept.message = ''
    picks.clear()
    return `Committed ${count(n)} (${id}).`
  }, '.commit textarea', '.branch')
  const goTo = (to: string, isNew = false) => act('Switching…', async () => {
    const along = files.length && !isNew ? ' What you haven’t committed came along.' : ''
    await saved()
    const left = await git.goTo(to, isNew)
    naming = false
    picks.clear()
    return `Now on ${seenName(to)}.${along}${left ? `\n${left}` : ''}`
  }, '.top input', '.branch')
  const unname = () => { naming = false; focus('.branch') }
  const start = () => act('Starting…', async () => { await git.init(); return '' }, '.commit textarea', '.branch')

  async function back() {
    const was = chosen
    chosen = ''
    await tick()
    pane?.querySelector<HTMLElement>(`[data-path="${CSS.escape(was)}"]`)?.focus()
  }
  async function choose(path: string) {
    chosen = path
    kept.error = kept.notice = ''
    await tick()
    if (narrow) pane?.querySelector<HTMLElement>('.diff button')?.focus()
  }
  const first = (s: string) => s.split('\n', 1)[0]
  const rest = (s: string) => s.slice(first(s).length + 1)
  const base = (p: string) => p.slice(p.replace(/\/$/, '').lastIndexOf('/') + 1)
  const folder = (p: string) => p.slice(0, -base(p).length - 1)
</script>

<svelte:window onfocus={load} />

{#snippet told(text: string, cls: string)}
  <div class={['told', cls]}>
    <p>{first(text)}</p>
    {#if rest(text).trim()}<pre>{rest(text)}</pre>{/if}
  </div>
{/snippet}

<div class="git" bind:this={pane} bind:clientWidth={width}>
  {#if trusted === false}
    <div class="empty">
      <p>Git keeps every version you commit. To show what changed here, Orbis runs the git on this computer, and a folder’s own Git settings can start other programs.{#if $above}{' '}This folder is part of the repository in {seenName($above)}, so the settings of that one count.{/if}</p>
      <button class="primary" onclick={ask}>Show changes</button>
      {#if kept.error}{@render told(kept.error, 'bad')}{/if}
    </div>
  {:else if unread}
    <div class="empty" role="alert">{@render told(unread, 'bad')}<button class="line" onclick={load}>Try again</button></div>
  {:else if repo && !repo.installed}
    <div class="empty">
      <p>Git isn’t installed on this computer. Get it from git-scm.com, then open Orbis again.</p>
      <button class="line" onclick={() => api.openExternal('https://git-scm.com/downloads').catch((e) => (kept.error = String(e)))}>Open git-scm.com</button>
      {#if kept.error}{@render told(kept.error, 'bad')}{/if}
    </div>
  {:else if repo && !repo.repo}
    <div class="empty">
      <p>This folder isn’t a Git repository yet. Starting one lets you commit, which saves a version of your files. Getting an old version back needs a terminal. It adds a hidden .git folder and changes none of your files. Nothing leaves this computer.</p>
      <button class="primary" disabled={!!kept.busy} onclick={start}>Start a repository here</button>
      {#if kept.error}{@render told(kept.error, 'bad')}{/if}
    </div>
  {:else if repo}
    <div class="top">
      <div class="where">
        <button class="line branch" aria-haspopup="menu" aria-expanded={picking} disabled={!!kept.busy || !!repo.busy} title="Switch branch" aria-label="{repo.branch === null ? 'No branch' : `Branch ${seenName(repo.branch)}`}. Switch branch" onclick={() => (picking = !picking)}>
          <Icon name="git" /><span>{repo.branch === null ? 'No branch' : seenName(repo.branch)}</span><Icon name="updown" />
        </button>
        {#if picking}
          <div class="menu" role="menu" aria-label="Branches" {@attach (el) => menu(el, () => (picking = false)).destroy}>
            {#each repo.branches as b (b)}
              <button role="menuitemradio" aria-checked={b === repo.branch} onclick={() => { picking = false; if (b !== repo?.branch) goTo(b) }}><span class="tick">{#if b === repo.branch}<Icon name="check" />{/if}</span>{seenName(b)}</button>
            {/each}
            {#if repo.branches.length}<hr />{/if}
            <button role="menuitem" onclick={() => { picking = false; name = ''; naming = true }}><span class="tick"><Icon name="plus" /></span>New branch</button>
          </div>
        {/if}
      </div>
      {#if naming}
        <form onsubmit={(e) => { e.preventDefault(); const to = name.trim().replace(/\s+/g, '-'); if (to) goTo(to, true) }}>
          <input {@attach (el) => el.focus()} bind:value={name} aria-label="Name of the new branch" placeholder="Name of the new branch" spellcheck="false" onkeydown={(e) => { if (e.key === 'Escape') { e.preventDefault(); unname() } }} />
          <button class="line" type="submit" disabled={!name.trim() || !!kept.busy}>Make it</button>
          <button type="button" onclick={unname}>Cancel</button>
        </form>
      {/if}
      <button class="line again" onclick={() => { kept.error = kept.notice = ''; load() }}>Refresh</button>
    </div>

    <div class="news">
      <!-- Always here: a screen reader only reads out what changes in a region it knows. -->
      <div role="status">
        {#if kept.slow}<p class="say">Still working. {kept.busy === 'Switching…' ? 'Large files or a hook can take a while. Until it is done nothing you type is saved.' : 'If you sign your commits, look for a window asking for a passphrase.'}</p>{/if}
        {#if kept.error}{@render told(kept.error, 'bad')}{/if}
        {#if kept.notice}{@render told(kept.notice, '')}{/if}
      </div>
      {#if kept.slow}<button class="line" disabled={kept.stopping} onclick={stop}>{kept.stopping ? 'Stopping…' : 'Stop'}</button>{/if}
    </div>
    {#if repo.busy}
      <p class="say">A {repo.busy} is in progress. Finish it, or call it off, in a terminal: <code>git {repo.busy} --continue</code> or <code>git {repo.busy} --abort</code>. Until then nothing can be committed or switched here.</p>
      {#if files.some(conflict)}<p class="say">For each file marked conflict: open it, keep the lines you want, delete the <code>{'<<<<<<<'}</code>, <code>=======</code> and <code>{'>>>>>>>'}</code> lines, then run <code>git add</code> with its name in a terminal.</p>{/if}
    {:else if !repo.branch}
      <p class="say">You are on an older or loose commit ({repo.head}), not on a branch. Make a new branch to commit here, or switch to one.</p>
    {/if}
    {#if repo.part}<p class="say">This folder is part of a larger repository. Only changes in this folder are listed.</p>{/if}

    {#if !files.length && !repo.more}
      <div class="empty"><p>{repo.head ? 'Nothing has changed since the last commit.' : 'There is nothing here to commit yet.'}</p></div>
    {:else}
      <div class={['cols', { narrow }]}>
        {#if !narrow || !shown}
          <div class="left">
            {#if able.length}
              <label class="all"><input type="checkbox" checked={picked.length === able.length} {@attach (el) => { el.indeterminate = picked.length > 0 && picked.length < able.length }}
                onchange={(e) => pick(able, e.currentTarget.checked)} />{count(files.length)} changed</label>
              {#if staged && !picks.size && picked.length < able.length}<p class="say">Only what you had already staged is ticked.</p>{/if}
            {/if}
            <ul aria-label="Changed files">
              {#each files as f (f.path)}
                <li class={{ on: shown === f }}>
                  <input type="checkbox" checked={ticked(f)} disabled={!!f.why} title={f.why} aria-label="Commit {seenName(f.path)}" onchange={(e) => pick([f], e.currentTarget.checked)} />
                  <button data-path={f.path} aria-current={shown === f} title={seenName(f.path)} onclick={() => choose(f.path)}>
                    <span class={['file', { gone: f.kind === 'removed' }]}>{seenName(base(f.path))}</span><small>{conflict(f) ? 'conflict' : f.kind}</small>
                    {#if folder(f.path)}<small class="in">{seenName(folder(f.path))}</small>{/if}
                    {#if f.staged === 'part' && !f.why}<small class="in">Partly staged. All of it will be committed.</small>{/if}
                    {#if f.why}<small class="in">{f.why}.</small>{/if}
                  </button>
                </li>
              {/each}
            </ul>
            {#if repo.more}<p class="say">{count(repo.more)} more can’t be shown. Use a terminal for those.</p>{/if}
            <form class="commit" onsubmit={(e) => { e.preventDefault(); commit() }}>
              <textarea bind:value={kept.message} rows="2" aria-label="What changed" placeholder="What changed? (needed to commit)" onkeydown={(e) => { if (isMod(e) && e.key === 'Enter') { e.preventDefault(); commit() } }}></textarea>
              <button class="primary" title="{modKey} Enter" disabled={!!kept.busy || !!repo.busy || !repo.branch || !picked.length || !kept.message.trim()}>{kept.busy || `Commit ${count(picked.length)}${repo.branch ? ` to ${seenName(repo.branch)}` : ''}`}</button>
            </form>
          </div>
        {/if}
        {#if shown}<GitDiff file={shown} {onopen} onback={narrow ? back : undefined} />{/if}
      </div>
    {/if}
  {/if}
</div>

<style>
  .git { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 300px; padding: 12px 16px; overflow-y: auto; }
  .line { padding: 4px 10px; border: 1.5px solid var(--line); }
  .empty { max-width: 560px; margin: 32px auto; }
  .empty > p { margin: 0 0 12px; overflow-wrap: anywhere; }
  .top { display: flex; flex: none; flex-wrap: wrap; align-items: center; gap: 8px; }
  .where { position: relative; min-width: 0; }
  .branch { display: flex; align-items: center; gap: 7px; max-width: 320px; }
  .branch span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .top form { display: flex; flex: 1; gap: 6px; min-width: 240px; }
  .top input { flex: 1; min-width: 0; max-width: 260px; }
  .again { margin-left: auto; }
  .menu { position: absolute; z-index: 20; top: calc(100% + 4px); left: 0; width: 260px; max-height: 320px; overflow-y: auto; padding: 6px; border-radius: 12px; background: var(--sheet); box-shadow: 0 10px 32px #17122b4d; }
  .menu button { display: flex; align-items: center; gap: 9px; width: 100%; min-height: 32px; padding: 2px 8px; text-align: left; font-weight: 500; line-height: 1.2; overflow-wrap: anywhere; }
  .menu button:hover, .menu button:focus-visible { background: var(--sheet-2); }
  .menu button:focus-visible { outline-offset: -2px; }
  .menu hr { border: 0; border-top: 1px solid var(--line); margin: 6px 4px; }
  .tick { display: flex; flex: none; width: 17px; }
  .say { flex: none; margin: 0; color: var(--ink-2); overflow-wrap: anywhere; }
  .news { display: flex; flex: none; align-items: center; gap: 12px; }
  .news > div { flex: 0 1 auto; min-width: 0; }
  .news:not(:has(p)) { margin-top: -8px; } /* takes no room while it is empty */
  code { font: 13px var(--mono); }
  .told { flex: none; }
  .told p { margin: 0; font-weight: 600; overflow-wrap: anywhere; }
  .told.bad p { color: var(--danger); }
  .told pre { max-height: 140px; margin: 6px 0 0; overflow: auto; padding: 8px 12px; border-radius: 8px; background: var(--sheet-2); color: var(--ink-2); font: 13px/1.5 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; }
  .cols { flex: 1; display: grid; grid-template-columns: minmax(220px, 300px) minmax(0, 1fr); grid-template-rows: minmax(0, 1fr); gap: 16px; min-height: 220px; }
  .cols.narrow { grid-template-columns: minmax(0, 1fr); }
  .left { display: flex; flex-direction: column; gap: 6px; min-width: 0; min-height: 0; }
  .all { display: flex; flex: none; align-items: center; gap: 8px; min-height: 36px; padding: 0 6px; font-weight: 600; }
  ul { flex: 1; min-height: 60px; margin: 0; padding: 0; overflow-y: auto; list-style: none; }
  li { display: flex; align-items: flex-start; gap: 2px; padding-left: 6px; border-radius: 8px; }
  li:hover, li.on { background: var(--sheet-2); }
  li input { flex: none; margin-top: 10px; }
  li button { display: flex; flex: 1; flex-wrap: wrap; column-gap: 8px; min-width: 0; padding: 5px 8px; text-align: left; font-weight: 500; line-height: 1.3; }
  li button:focus-visible { outline-offset: -2px; }
  .file { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .file.gone { text-decoration: line-through; }
  small { color: var(--ink-2); font-size: 14px; }
  .in { width: 100%; overflow-wrap: anywhere; color: var(--ink-3); font-size: 13px; }
  .commit { display: flex; flex: none; flex-direction: column; gap: 6px; }
  textarea { resize: vertical; min-height: 40px; max-height: 200px; }
  .commit .primary { overflow-wrap: anywhere; }
</style>
