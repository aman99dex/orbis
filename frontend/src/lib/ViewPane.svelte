<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import * as api from './api'
  import { CARD_KEYS, kindOf, parse, show } from './props'
  import type { View } from './view'

  let { doc, onopen, onerror }: { doc: api.Doc; onopen: (p: string) => void; onerror: (e: unknown) => void } = $props()

  const path = $derived(doc.card.path)
  let cfg = $state<View>({ view: 'table' })
  let broken = $state(false)
  let revision = ''
  $effect(() => {
    void doc.revision
    untrack(() => {
      revision = doc.revision
      try {
        const v = JSON.parse(doc.content)
        broken = !['table', 'board', 'calendar'].includes(v?.view)
        if (!broken) cfg = v
      } catch { broken = true }
    })
  })
  const folder = $derived(cfg.folder ?? path.split('/').slice(0, -1).join('/'))

  let all = $state<api.PropRow[]>([])
  const load = () => api.rows(folder).then((r) => (all = r)).catch(onerror)
  $effect(() => { void folder; untrack(load) })
  onMount(() => api.onVaultChanged(load))

  async function save(patch: Partial<View>) {
    cfg = { ...cfg, ...patch }
    try { revision = await api.saveContent(path, JSON.stringify(cfg, null, 2) + '\n', revision) } catch (e) { onerror(e) }
  }

  // A status board starts with the usual columns, so there is somewhere to drag to.
  const showAs = (view: View['view']) =>
    save({ view, ...(view === 'board' && !cfg.order && String(cfg.group || 'status') === 'status' ? { order: ['todo', 'doing', 'done'] } : {}) })

  const keys = $derived([...new Set(all.flatMap((r) => Object.keys(r.props)))].sort())
  const columns = $derived(Array.isArray(cfg.columns) ? [...new Set(cfg.columns.map(String))].filter((c) => c !== 'title') : keys.slice(0, 6))
  const value = (r: api.PropRow, by: string) => (by === 'title' ? r.title : r.props[by])

  const shown = $derived.by(() => {
    const words = String(cfg.filter ?? '').toLowerCase().split(/\s+/).filter(Boolean)
    const out = all.filter((r) => {
      if (!words.length) return true
      const text = `${r.title} ${Object.entries(r.props).map(([k, v]) => `${k}:${show(v)}`).join(' ')}`.toLowerCase()
      return words.every((w) => text.includes(w))
    })
    const by = cfg.sort?.by ?? 'title', dir = cfg.sort?.desc ? -1 : 1
    return out.sort((a, b) => {
      const x = show(value(a, by)), y = show(value(b, by))
      if (!x || !y) return x === y ? 0 : x ? -1 : 1 // empty last either way
      return dir * x.localeCompare(y, undefined, { numeric: true })
    })
  })
  const sortBy = (by: string) => save({ sort: { by, desc: cfg.sort?.by === by && !cfg.sort.desc } })

  async function set(r: api.PropRow, key: string, v: api.Value | null) {
    r.props = v === null ? Object.fromEntries(Object.entries(r.props).filter(([k]) => k !== key)) : { ...r.props, [key]: v }
    try { await api.setProperty(r.path, key, v) } catch (e) { onerror(e) }
    await load()
  }

  async function add(title: string, key?: string, v?: api.Value) {
    try {
      const p = await api.create('note', title, folder || null)
      if (key && v !== undefined) await api.setProperty(p, key, v)
      await load()
    } catch (e) { onerror(e) }
  }
  function addKey(e: KeyboardEvent & { currentTarget: HTMLInputElement }, key?: string, v?: api.Value) {
    const title = e.currentTarget.value.trim()
    if (e.key !== 'Enter' || !title) return
    e.currentTarget.value = ''
    add(title, key, v)
  }

  // Only the rows in sight are in the page.
  const ROW = 34, CARD = 64
  let top = $state(0), height = $state(600)
  const first = $derived(Math.max(0, Math.min(Math.floor(top / ROW), shown.length - 1) - 8))
  const windowed = $derived(shown.slice(first, first + Math.ceil(height / ROW) + 16))

  // Table cells
  let editing = $state<{ path: string; key: string } | null>(null)
  const focus = (el: HTMLInputElement) => { el.focus(); if (el.type === 'text') el.select() }
  function commit(r: api.PropRow, key: string, el: HTMLInputElement) {
    if (!editing) return // Escape
    editing = null
    const old = r.props[key]
    if (el.value === show(old)) return
    set(r, key, parse(old === undefined ? 'text' : kindOf(old), el.value))
  }
  async function cellKeys(e: KeyboardEvent & { currentTarget: HTMLInputElement }) {
    const el = e.currentTarget, cell = el.parentElement!
    if (e.key === 'Escape') editing = null
    else if (e.key !== 'Enter') return
    else el.blur()
    e.preventDefault()
    await tick()
    cell.querySelector('button')?.focus()
  }
  let newColumn = $state('')
  function addColumn(e: SubmitEvent) {
    e.preventDefault()
    const k = newColumn.trim()
    newColumn = ''
    if (k && !columns.includes(k) && !CARD_KEYS.includes(k)) save({ columns: [...columns, k] })
  }

  // Board
  const group = $derived(String(cfg.group || 'status'))
  const lanes = $derived.by(() => {
    const by = new Map<string, api.PropRow[]>()
    for (const v of Array.isArray(cfg.order) ? cfg.order : []) by.set(String(v), [])
    for (const r of shown) {
      const v = show(r.props[group])
      if (!by.has(v)) by.set(v, [])
      by.get(v)!.push(r)
    }
    if (!by.has('')) by.set('', [])
    return [...by].sort((a, b) => Number(b[0] === '') - Number(a[0] === ''))
      .map(([name, cards]) => ({ name, cards }))
      .filter((l) => l.name || l.cards.length || !Array.isArray(cfg.order))
  })
  let scrolls = $state<Record<string, number>>({})
  let boardHeight = $state(500)
  const slice = (name: string, cards: api.PropRow[]) => {
    const a = Math.max(0, Math.min(Math.floor((scrolls[name] ?? 0) / CARD), cards.length - 1) - 5)
    return { a, cards: cards.slice(a, a + Math.ceil(boardHeight / CARD) + 10) }
  }
  const moveTo = (r: api.PropRow, lane: string) => show(r.props[group]) !== lane && set(r, group, lane || null)

  let drag = $state<{ row: api.PropRow; x: number; y: number; from: [number, number]; over: string | null; moved: boolean } | null>(null)
  let dragged = false
  function down(e: PointerEvent, row: api.PropRow) {
    if (e.button !== 0) return
    drag = { row, x: e.clientX, y: e.clientY, from: [e.clientX, e.clientY], over: null, moved: false }
    dragged = false
  }
  function move(e: PointerEvent) {
    if (!drag) return
    drag.x = e.clientX; drag.y = e.clientY
    drag.moved ||= Math.hypot(e.clientX - drag.from[0], e.clientY - drag.from[1]) > 5
    const lane = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-lane]')
    drag.over = lane?.dataset.lane ?? null
  }
  function up() {
    if (drag?.moved) { dragged = true; if (drag.over !== null) moveTo(drag.row, drag.over) }
    drag = null
  }

  let board = $state<HTMLDivElement>()
  async function cardKeys(e: KeyboardEvent, r: api.PropRow, at: number, i: number) {
    const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
    const down = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0
    if (!step && !down) return
    e.preventDefault()
    let lane = at + step, index = i + down
    if (lane < 0 || lane >= lanes.length) return
    if (step && e.shiftKey) {
      const name = lanes[lane].name
      await moveTo(r, name)
      index = lanes.find((l) => l.name === name)?.cards.findIndex((c) => c.path === r.path) ?? 0
    }
    const cards = lanes[lane].cards
    index = Math.max(0, Math.min(index, cards.length - 1))
    if (!cards[index]) return
    const el = board?.querySelectorAll<HTMLElement>('.cards')[lane]
    if (el && (index * CARD < el.scrollTop || (index + 1) * CARD > el.scrollTop + el.clientHeight)) el.scrollTop = index * CARD - el.clientHeight / 2
    scrolls[lanes[lane].name] = el?.scrollTop ?? 0
    await tick()
    board?.querySelector<HTMLElement>(`[data-path="${CSS.escape(cards[index].path)}"]`)?.focus()
  }

  // Calendar
  const dateKey = $derived(String(cfg.date || 'due'))
  let month = $state(new Date().toLocaleDateString('sv').slice(0, 7))
  const days = $derived.by(() => {
    const [y, m] = month.split('-').map(Number)
    const lead = (new Date(y, m - 1, 1).getDay() + 6) % 7
    const by = new Map<string, api.PropRow[]>()
    for (const r of shown) {
      const d = show(r.props[dateKey]).slice(0, 10)
      if (d.startsWith(month)) by.set(d, [...(by.get(d) ?? []), r])
    }
    return [...Array(lead).fill(null), ...Array.from({ length: new Date(y, m, 0).getDate() }, (_, i) => {
      const d = `${month}-${String(i + 1).padStart(2, '0')}`
      return { d, n: i + 1, notes: by.get(d) ?? [] }
    })]
  })
  function turn(step: number) {
    const [y, m] = month.split('-').map(Number)
    month = new Date(y, m - 1 + step, 15).toLocaleDateString('sv').slice(0, 7)
  }
</script>

<svelte:window onpointermove={move} onpointerup={up} onpointercancel={() => (drag = null)} />

{#if broken}
  <p class="none">This view file isn't valid. Use Edit to fix it; it needs "view": "table", "board" or "calendar".</p>
{:else}
  <div class="view">
    <div class="bar">
      <div role="group" aria-label="View as">
        {#each ['table', 'board', 'calendar'] as const as v (v)}
          <button aria-pressed={cfg.view === v} onclick={() => showAs(v)}>{v[0].toUpperCase() + v.slice(1)}</button>
        {/each}
      </div>
      <input type="search" aria-label="Filter" placeholder="Filter" value={cfg.filter ?? ''}
        oninput={(e) => (cfg.filter = e.currentTarget.value)} onchange={() => save({})} />
      {#if cfg.view !== 'table'}
        <label>{cfg.view === 'board' ? 'Columns by' : 'Date from'}
          <input class="prop" list="view-keys" value={cfg.view === 'board' ? group : dateKey}
            onchange={(e) => save(cfg.view === 'board' ? { group: e.currentTarget.value.trim(), order: undefined } : { date: e.currentTarget.value.trim() })} />
        </label>
        <datalist id="view-keys">{#each keys as k (k)}<option value={k}></option>{/each}</datalist>
      {:else}
        <form onsubmit={addColumn}><input class="prop" aria-label="Add a column" placeholder="Add a column" list="view-keys" bind:value={newColumn} /></form>
        <datalist id="view-keys">{#each keys as k (k)}<option value={k}></option>{/each}</datalist>
      {/if}
      <span class="count">{shown.length} {shown.length === 1 ? 'note' : 'notes'}</span>
    </div>

    {#if cfg.view === 'table'}
      <div class="scroll" bind:clientHeight={height} onscroll={(e) => (top = e.currentTarget.scrollTop)}>
        <table style="min-width:{240 + columns.length * 120}px">
          <thead><tr>
            {#each ['title', ...columns] as c (c)}
              <th aria-sort={cfg.sort?.by === c ? (cfg.sort.desc ? 'descending' : 'ascending') : undefined}>
                <button class="sort" onclick={() => sortBy(c)}>{c === 'title' ? 'Title' : c}{cfg.sort?.by === c ? (cfg.sort.desc ? ' ↓' : ' ↑') : ''}</button>
                {#if c !== 'title'}<button class="hide" aria-label="Remove column {c}" onclick={() => save({ columns: columns.filter((x) => x !== c) })}>×</button>{/if}
              </th>
            {/each}
          </tr></thead>
          <tbody>
            {#if first}<tr style="height:{first * ROW}px"></tr>{/if}
            {#each windowed as r (r.path)}
              <tr>
                <td><button class="open" onclick={() => onopen(r.path)} title={r.path}>{r.title}</button></td>
                {#each columns as c (c)}
                  {@const v = r.props[c]}
                  <td>
                    {#if typeof v === 'boolean'}
                      <input type="checkbox" checked={v} aria-label="{c} of {r.title}" onchange={(e) => set(r, c, e.currentTarget.checked)} />
                    {:else if editing?.path === r.path && editing.key === c}
                      <input use:focus type={v === undefined || kindOf(v) === 'list' ? 'text' : kindOf(v)} step="any" value={show(v)} aria-label="{c} of {r.title}"
                        onkeydown={cellKeys} onblur={(e) => commit(r, c, e.currentTarget)} />
                    {:else}
                      <button class="cell" aria-label="{c} of {r.title}: {show(v) || 'empty'}" onclick={() => (editing = { path: r.path, key: c })}>{show(v)}</button>
                    {/if}
                  </td>
                {/each}
              </tr>
            {/each}
            {#if shown.length > first + windowed.length}<tr style="height:{(shown.length - first - windowed.length) * ROW}px"></tr>{/if}
          </tbody>
        </table>
      </div>
      <input class="new" aria-label="New note title" placeholder="New note: type a title and press Enter" onkeydown={(e) => addKey(e)} />
    {:else if cfg.view === 'board'}
      <div class="board" bind:this={board} bind:clientHeight={boardHeight}>
        {#each lanes as l, at (l.name)}
          <section class="lane" data-lane={l.name} class:over={drag?.moved && drag.over === l.name} aria-label={l.name || `No ${group}`}>
            <h3>{l.name || `No ${group}`} <span>{l.cards.length}</span></h3>
            <div class="cards" onscroll={(e) => (scrolls[l.name] = e.currentTarget.scrollTop)}>
              <div style="height:{l.cards.length * CARD}px; position:relative">
                {#each [slice(l.name, l.cards)] as s}
                  <ul style="top:{s.a * CARD}px">
                    {#each s.cards as r, j (r.path)}
                      <li><button class="card" data-path={r.path} class:lifted={drag?.moved && drag.row.path === r.path}
                        title="{r.title}. Shift and the left or right arrow move it to another column"
                        onpointerdown={(e) => down(e, r)} onclick={() => !dragged && onopen(r.path)} onkeydown={(e) => cardKeys(e, r, at, s.a + j)}>
                        <b>{r.title}</b>
                        <small>{columns.filter((c) => c !== group && r.props[c] !== undefined).slice(0, 3).map((c) => `${c}: ${show(r.props[c])}`).join(' · ')}</small>
                      </button></li>
                    {/each}
                  </ul>
                {/each}
              </div>
            </div>
            <input aria-label="Add a note to {l.name || `No ${group}`}" placeholder="Add a note" onkeydown={(e) => addKey(e, l.name ? group : undefined, l.name)} />
          </section>
        {/each}
      </div>
      {#if drag?.moved}<div class="ghost" style="left:{drag.x + 8}px; top:{drag.y + 8}px">{drag.row.title}</div>{/if}
    {:else}
      <div class="month">
        <button aria-label="Previous month" onclick={() => turn(-1)}>‹</button>
        <b>{new Date(`${month}-15`).toLocaleDateString(undefined, { month: 'long', year: 'numeric' })}</b>
        <button aria-label="Next month" onclick={() => turn(1)}>›</button>
      </div>
      {#if !all.some((r) => r.props[dateKey] !== undefined)}
        <p class="none">Give a note a <code>{dateKey}</code> property (like 2026-12-31) to see it here.</p>
      {/if}
      <div class="scroll">
        <div class="days">
          {#each ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'] as d (d)}<span>{d}</span>{/each}
          {#each days as d, i (d?.d ?? i)}
            <div class:pad={!d}>
              {#if d}
                <time datetime={d.d}>{d.n}</time>
                {#each d.notes as r (r.path)}<button onclick={() => onopen(r.path)} title={r.title}>{r.title}</button>{/each}
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}
  </div>
{/if}

<style>
  .view { display: flex; flex-direction: column; height: 100%; min-height: 0; padding: 0 22px 14px; font-size: 15px; }
  .none { padding: 22px; color: var(--ink-2); }
  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding-bottom: 8px; }
  .bar input { width: 180px; padding: 3px 8px; }
  .bar input.prop { width: 130px; }
  label { display: flex; align-items: center; gap: 6px; color: var(--ink-2); }
  .count { margin-left: auto; color: var(--ink-2); }
  .scroll { flex: 1; min-height: 0; overflow: auto; scrollbar-width: thin; scrollbar-color: var(--chrome-2) transparent; overflow-anchor: none; }
  table { width: 100%; border-collapse: collapse; table-layout: fixed; }
  th { position: sticky; top: 0; z-index: 1; background: var(--sheet); text-align: left; border-bottom: 1.5px solid var(--line); height: 34px; padding: 0; white-space: nowrap; }
  th:first-child, td:first-child { width: 34%; position: sticky; left: 0; background: var(--sheet); }
  th:first-child { z-index: 2; }
  .sort { font-weight: 750; padding: 3px 6px; }
  .hide { padding: 0 6px; color: var(--ink-2); opacity: 0; }
  th:hover .hide, .hide:focus-visible { opacity: 1; }
  td { height: 34px; padding: 0; border-bottom: 1px solid var(--line); overflow: hidden; }
  td input:not([type="checkbox"]) { height: 30px; padding: 2px 6px; }
  td input[type="checkbox"] { margin-left: 6px; }
  .cell, .open { display: block; width: 100%; height: 32px; padding: 0 6px; border-radius: 6px; text-align: left; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .open { font-weight: 650; }
  .cell:focus-visible, .open:focus-visible { outline-offset: -2px; }
  .new { flex: none; margin-top: 8px; }
  .board { flex: 1; min-height: 0; display: flex; gap: 10px; overflow-x: auto; }
  .lane { display: flex; flex-direction: column; flex: 0 0 240px; min-height: 0; padding: 8px; border-radius: 12px; background: var(--sheet-2); border: 2px solid transparent; }
  .lane.over { border-color: var(--agent); }
  h3 { margin: 0 0 6px; padding: 0 4px; font-size: 15px; font-weight: 750; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  h3 span { color: var(--ink-2); font-weight: 500; }
  .cards { flex: 1; min-height: 0; overflow-y: auto; scrollbar-width: thin; scrollbar-color: var(--chrome-2) transparent; overflow-anchor: none; }
  ul { position: absolute; left: 0; right: 0; list-style: none; margin: 0; padding: 0; }
  li { height: 64px; padding-bottom: 6px; }
  .card { display: block; width: 100%; height: 58px; padding: 6px 10px; border-radius: 10px; background: var(--sheet); text-align: left; cursor: grab; touch-action: none; user-select: none; }
  .card:hover { background: var(--sheet); box-shadow: inset 0 0 0 1.5px var(--line); }
  .card:focus-visible { outline-offset: -2px; }
  .card.lifted { opacity: .4; }
  .card b, .card small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .card b { font-weight: 650; }
  .card small { color: var(--ink-2); font-size: 13.5px; font-weight: 500; min-height: 1lh; }
  .lane > input { flex: none; margin-top: 4px; }
  .ghost { position: fixed; z-index: 50; pointer-events: none; max-width: 220px; padding: 8px 12px; border-radius: 10px; background: var(--btn); color: var(--btn-ink); font-weight: 650; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .month { display: flex; align-items: center; gap: 8px; padding-bottom: 6px; }
  .month b { min-width: 150px; text-align: center; }
  .days { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 4px; }
  .days > span { color: var(--ink-2); font-weight: 650; }
  .days > div { min-height: 84px; padding: 4px; border-radius: 8px; border: 1px solid var(--line); }
  .days > div.pad { border-color: transparent; }
  time { color: var(--ink-2); font-size: 13.5px; }
  .days button { display: block; width: 100%; padding: 1px 4px; text-align: left; font-size: 13.5px; background: var(--sheet-2); margin-top: 2px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
