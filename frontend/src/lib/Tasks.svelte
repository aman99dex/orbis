<script module lang="ts">
  const kept = { by: 'note' as 'note' | 'due', show: 'open' as 'open' | 'done' | 'overdue' }
</script>

<script lang="ts">
  import { onMount } from 'svelte'
  import * as api from './api'
  import Names from './Names.svelte'
  import './panes.css'

  let { cards, onopen }: { cards: api.Card[]; onopen: (path: string, line: number) => void } = $props()

  let tasks = $state.raw<api.Task[] | null>(null)
  let unread = $state.raw<api.Unread[]>([]), capped = $state(false)
  let by = $state(kept.by), show = $state(kept.show)
  $effect(() => { kept.by = by; kept.show = show })
  let error = $state('')

  async function load() {
    try { const got = await api.tasks(); tasks = got.items; unread = got.unread; capped = got.capped } catch (e) { error = String(e) }
  }
  onMount(() => { load(); return api.onVaultChanged(load) })

  const now = new Date()
  const today = [now.getFullYear(), now.getMonth() + 1, now.getDate()].map((n) => String(n).padStart(2, '0')).join('-')
  const late = (t: api.Task) => !t.done && !!t.due && t.due < today
  const title = (p: string) => cards.find((c) => c.path === p)?.title ?? p

  const groups = $derived.by(() => {
    const out = new Map<string, api.Task[]>()
    const list = (tasks ?? []).filter((t) => (show === 'open' ? !t.done : show === 'done' ? t.done : late(t)))
    if (by === 'due') list.sort((a, b) => (a.due || '9999').localeCompare(b.due || '9999'))
    for (const t of list) {
      const k = by === 'note' ? t.path : t.due
      out.set(k, [...(out.get(k) ?? []), t])
    }
    return [...out]
  })

  async function tickTask(t: api.Task, box: HTMLInputElement) {
    error = ''
    try { await api.setTask(t, box.checked) } catch (e) { box.checked = t.done; error = String(e).replace('CONFLICT: ', '') }
    await load()
  }
</script>

<div class="pane tasks">
  <div class="controls">
    <span role="group" aria-label="Show">
      {#each [['open', 'Open'], ['done', 'Done'], ['overdue', 'Overdue']] as const as [v, label] (v)}
        <button aria-pressed={show === v} onclick={() => (show = v)}>{label}</button>
      {/each}
    </span>
    <span role="group" aria-label="Group">
      <button aria-pressed={by === 'note'} onclick={() => (by = 'note')}>By note</button>
      <button aria-pressed={by === 'due'} onclick={() => (by = 'due')}>By due date</button>
    </span>
  </div>
  {#if error}<p class="status bad" role="alert">{error}</p>{/if}
  {#if capped}<p class="status">Only the first {tasks?.length} tasks are listed. There are more.</p>{/if}
  {#each unread as u (u.reason)}<Names what="Not looked in ({u.reason})" names={u.paths} count={u.count} />{/each}
  {#if tasks && !groups.length}<p class="status">No {show} tasks. Write “- [ ] something” in a note, with “due: 2026-01-31” if it has a date.</p>{/if}
  {#each groups as [k, list] (k)}
    <h3 class:bad={by === 'due' && !!k && k < today && show !== 'done'}>{by === 'note' ? title(k) : k || 'No date'}{#if by === 'note'} <small>{k}</small>{/if}</h3>
    <ul>
      {#each list as t (t.path + ':' + t.line + t.raw)}
        <li>
          <input type="checkbox" checked={t.done} aria-label="Done: {t.text}" onchange={(e) => tickTask(t, e.currentTarget)} />
          <button class="go" title={t.path} onclick={() => onopen(t.path, t.line)}>{t.text || '(empty)'}{#if by === 'due'} <small>{title(t.path)}</small>{/if}{#if late(t)} <small class="bad">overdue</small>{/if}</button>
        </li>
      {/each}
    </ul>
  {/each}
</div>

<style>
  .controls span { display: flex; gap: 4px; margin-right: 12px; }
  small { margin-left: 8px; color: var(--ink-2); font-size: 14px; }
</style>
