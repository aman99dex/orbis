<script module lang="ts">
  let chosen = ''
</script>

<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import * as api from './api'
  import Names from './Names.svelte'
  import Undo from './Undo.svelte'
  import './panes.css'

  let { cards, onopen }: { cards: api.Card[]; onopen: (path: string) => void } = $props()

  let tags = $state.raw<{ tag: string; paths: string[] }[] | null>(null)
  let unread = $state.raw<api.Unread[]>([])
  let picked = $state(chosen)
  $effect(() => { chosen = picked })
  let name = $state('')
  let removing = $state(false)
  let done = $state.raw<api.Outcome | null>(null)
  let error = $state('')

  async function load() {
    try { const got = await api.tags(); tags = got.items; unread = got.unread } catch (e) { error = String(e) }
  }
  onMount(() => { load(); return api.onVaultChanged(load) })

  // "a" takes in "a/b", so its count and its notes do too.
  const under = (t: string) => {
    const low = t.toLowerCase()
    return (tags ?? []).filter((x) => x.tag.toLowerCase() === low || x.tag.toLowerCase().startsWith(low + '/'))
  }
  const all = $derived.by(() => {
    const seen = new Map<string, string>()
    for (const t of tags ?? []) {
      const parts = t.tag.split('/')
      parts.forEach((_, i) => { const p = parts.slice(0, i + 1).join('/'); if (!seen.has(p.toLowerCase())) seen.set(p.toLowerCase(), p) })
    }
    return [...seen.values()].sort((a, b) => a.localeCompare(b)).map((tag) => ({ tag, paths: [...new Set(under(tag).flatMap((x) => x.paths))].sort() }))
  })
  const current = $derived(all.find((t) => t.tag.toLowerCase() === picked.toLowerCase()))
  const title = (p: string) => cards.find((c) => c.path === p)?.title ?? p
  const merging = $derived(!!current && name.trim().toLowerCase() !== current.tag.toLowerCase() && all.some((t) => t.tag.toLowerCase() === name.trim().replace(/^#/, '').toLowerCase()))

  function choose(tag: string) {
    picked = tag; name = tag; removing = false; error = ''
  }
  // Coming back to the view: fill the box once, not again when it is emptied to retype.
  $effect(() => { const t = current?.tag; if (t) untrack(() => { name ||= t }) })

  async function change(to: string | null) {
    if (!current) return
    error = ''
    try {
      done = await api.retag(current.tag, to)
      picked = to?.trim().replace(/^#/, '') ?? ''
      name = picked
      removing = false
      await load()
    } catch (e) { error = String(e) }
  }
</script>

<div class="pane tags">
  <Undo bind:done what="tag change" onchange={load} />
  {#if error}<p class="status bad" role="alert">{error}</p>{/if}
  {#each unread as u (u.reason)}<Names what="Not looked in ({u.reason})" names={u.paths} count={u.count} />{/each}
  {#if tags && !all.length}<p class="status">No tags yet. Write #tag in a note, or add tags to its card.</p>{/if}
  <ul class="all" aria-label="All tags">
    {#each all as t (t.tag)}
      <li><button aria-pressed={current?.tag === t.tag} onclick={() => choose(t.tag)}>#{t.tag} <small>{t.paths.length}</small></button></li>
    {/each}
  </ul>
  {#if current}
    <h3>#{current.tag}</h3>
    <form class="controls" onsubmit={(e) => { e.preventDefault(); if (name.trim() && name.trim() !== current.tag) change(name) }}>
      <input bind:value={name} aria-label="New name for the tag" spellcheck="false" />
      <button type="submit" disabled={!name.trim() || name.trim() === current.tag}>{merging ? 'Merge everywhere' : 'Rename everywhere'}</button>
      {#if removing}
        <button type="button" class="bad" onclick={() => change(null)}>Remove from {current.paths.length} {current.paths.length === 1 ? 'note' : 'notes'}</button>
        <button type="button" onclick={() => (removing = false)}>Cancel</button>
      {:else}
        <button type="button" onclick={() => (removing = true)}>Remove tag</button>
      {/if}
    </form>
    <ul class="notes">
      {#each current.paths as p (p)}<li><button class="go" title={p} onclick={() => onopen(p)}>{title(p)}</button></li>{/each}
    </ul>
  {/if}
</div>

<style>
  .all { display: flex; flex-wrap: wrap; gap: 4px; }
  .all button { border: 1.5px solid var(--line); }
  .all button[aria-pressed="true"] { border-color: var(--agent); }
  small { color: var(--ink-2); }
</style>
