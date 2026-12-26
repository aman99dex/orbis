<script module lang="ts">
  // Kept while you look at a result and come back.
  const kept = { text: '', with: '', replacing: false, case: false, word: false, regex: false, done: null as import('./api').Outcome | null }
</script>

<script lang="ts">
  import { onMount } from 'svelte'
  import { SvelteSet } from 'svelte/reactivity'
  import * as api from './api'
  import Names from './Names.svelte'
  import Undo from './Undo.svelte'
  import './panes.css'

  let { cards, onopen }: { cards: api.Card[]; onopen: (path: string, line: number) => void } = $props()

  let text = $state(kept.text), withText = $state(kept.with), replacing = $state(kept.replacing)
  let matchCase = $state(kept.case), word = $state(kept.word), regex = $state(kept.regex)
  let done = $state.raw(kept.done)
  $effect(() => { Object.assign(kept, { text, with: withText, replacing, case: matchCase, word, regex, done }) })

  // The results, with the search that made them: replacing uses exactly what was previewed.
  let shown = $state.raw<{ query: api.Query; with: string; found: api.Found } | null>(null)
  let error = $state('')
  let busy = $state(false)
  const off = new SvelteSet<string>()
  // The revision is part of it: a file that changed starts with every line ticked again.
  const key = (f: { path: string; revision: string }, line: number) => `${line}:${f.revision}:${f.path}`
  let run = 0
  let timer: ReturnType<typeof setTimeout>

  async function search() {
    clearTimeout(timer)
    const n = ++run
    const query = { text, case: matchCase, word, regex }, w = replacing ? withText : ''
    if (!query.text) { shown = null; error = ''; stale = false; return }
    try {
      const found = await api.find(query, w)
      if (n !== run) return
      if (JSON.stringify(query) !== JSON.stringify(shown?.query)) off.clear() // new replacement words keep the ticks
      shown = { query, with: w, found }
      error = ''
      stale = false
    } catch (e) {
      if (n === run) { shown = null; error = String(e); stale = false }
    }
  }
  $effect(() => {
    void [text, replacing && withText, matchCase, word, regex]
    run++ // what is on screen is no longer what was asked for
    stale = true
    clearTimeout(timer)
    timer = setTimeout(search, 200)
  })
  let stale = $state(false)
  onMount(() => api.onVaultChanged(() => search()))

  const title = (p: string) => cards.find((c) => c.path === p)?.title ?? p
  // A file too large for Orbis to change is listed, but never picked.
  const ticked = (f: api.Found['files'][number]) => (f.big ? [] : f.hits.filter((h) => !off.has(key(f, h.line))))
  const lines = $derived(shown?.found.files.reduce((n, f) => n + f.hits.length, 0) ?? 0)
  const chosen = $derived(shown?.found.files.reduce((n, f) => n + ticked(f).length, 0) ?? 0)

  async function apply() {
    if (!shown || busy || stale) return
    busy = true
    const picks = shown.found.files
      .map((f) => ({ path: f.path, revision: f.revision, lines: ticked(f).map((h) => h.line) }))
      .filter((p) => p.lines.length)
    try {
      done = await api.replace(shown.query, shown.with, picks)
      await search()
    } catch (e) { error = String(e) }
    busy = false
  }
  const focus = (el: HTMLInputElement) => { el.focus(); el.select() }
</script>

<div class="pane find">
  <div class="controls" role="search">
    <input use:focus bind:value={text} aria-label="Find" placeholder="Find in all notes and code" spellcheck="false" onkeydown={(e) => e.key === 'Enter' && search()} />
    <button aria-pressed={matchCase} onclick={() => (matchCase = !matchCase)}>Match case</button>
    <button aria-pressed={word} onclick={() => (word = !word)}>Whole word</button>
    <button aria-pressed={regex} onclick={() => (regex = !regex)}>Regular expression</button>
    <button aria-pressed={replacing} onclick={() => (replacing = !replacing)}>Replace</button>
  </div>
  {#if replacing}
    <div class="controls">
      <input bind:value={withText} aria-label="Replace with" placeholder={regex ? 'Replace with ($1 is the first group)' : 'Replace with'} spellcheck="false" />
      <button class="apply" disabled={!shown || !chosen || busy || stale} onclick={apply}>Replace on {chosen} {chosen === 1 ? 'line' : 'lines'}</button>
    </div>
  {/if}
  <Undo bind:done what="replace" onchange={search} />
  {#if error}<p class="status bad" role="alert">{error}</p>{/if}
  {#if shown}
    <p class="status" role="status">{lines ? `${lines} matching ${lines === 1 ? 'line' : 'lines'} in ${shown.found.files.length} ${shown.found.files.length === 1 ? 'file' : 'files'}` : 'No matches'}{shown.found.capped ? '. There are more: narrow the search to see them' : ''}</p>
    {#each shown.found.unread as u (u.reason)}<Names what="Not searched ({u.reason})" names={u.paths} count={u.count} />{/each}
    {#each shown.found.files as f (f.path)}
      <h3 title={f.path}>{title(f.path)} <small>{f.path}</small></h3>
      {#if f.big}<p class="status">Over 8 MB, so Orbis can't open or change it.</p>{/if}
      <ul>
        {#each f.hits as h (h.line)}
          {@const k = key(f, h.line)}
          <li>
            {#if replacing && !f.big}<input type="checkbox" checked={!off.has(k)} aria-label="Replace line {h.line + 1} of {f.path}" onclick={() => (off.has(k) ? off.delete(k) : off.add(k))} />{/if}
            <button class="go" onclick={() => onopen(f.path, h.line)}><span class="n">{h.line + 1}</span>{#each h.pieces as p}{p.pre}{#if replacing && !f.big}<del>{p.hit}</del><ins>{p.new}</ins>{:else}<mark>{p.hit}</mark>{/if}{/each}{h.tail}</button>
          </li>
        {/each}
      </ul>
    {/each}
  {/if}
</div>

<style>
  .n { display: inline-block; min-width: 3.2em; color: var(--ink-3); font-size: 13px; }
  mark { background: var(--mark); color: inherit; }
  del { color: var(--danger); }
  ins { background: var(--agent-soft); text-decoration: none; }
</style>
