<script lang="ts" module>
  let next = 0
</script>

<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte'
  import * as api from './api'
  import Icon from './Icon.svelte'
  import { menu } from './menu'
  import type { Term } from './term'
  import { typed, type Ended, type Job } from './jobs'
  import AgentMenu from './AgentMenu.svelte'

  let { shown, setup, scale, root, files, aside, share, onhide, onmove, onfile, onerror }: {
    shown: boolean; setup: api.TerminalSetup; scale: number; root: string
    files: string[]
    /** Beside the page, whose part of the width is `share`, instead of under it. The elements stay where they are in the document, so shells and what they printed survive a move. */
    aside: boolean; share: number
    onhide: () => void
    onmove: () => void
    onfile: (path: string, line: number) => void
    onerror: (e: unknown) => void
  } = $props()

  type Tab = { key: number; shell: string; title: string; ended: number | null; term?: Term; job?: Job; done?: (e: Ended | null) => void }
  let tabs = $state.raw<Tab[]>([])
  let active = $state(0)
  let choosing = $state(false)
  let finding = $state(false)
  let query = $state('')
  let missed = $state(false)
  let warning = $state('')
  let said = $state('') // for screen readers, which can't see a program end
  let warned = 0
  let box = $state<HTMLElement>()
  const now = $derived(tabs.find((t) => t.key === active))
  const set = (key: number, change: Partial<Tab>) => (tabs = tabs.map((t) => (t.key === key ? { ...t, ...change } : t)))

  const usual = () => {
    const last = read('orbis-shell')
    return setup.shells.find((s) => s.name === last)?.name ?? setup.shells[0]?.name
  }
  function read(key: string) { try { return localStorage.getItem(key) ?? '' } catch { return '' } }
  function store(key: string, v: string) { try { localStorage.setItem(key, v) } catch {} }

  // A printed path, as a file of this folder: relative to it, whole, or just the end of one.
  const lower = $derived(new Map(files.map((f) => [f.toLowerCase(), f])))
  function find(path: string) {
    const p = path.replace(/\\/g, '/').toLowerCase(), top = root.replace(/\\/g, '/').toLowerCase().replace(/\/?$/, '/')
    return lower.get((p.startsWith(top) ? p.slice(top.length) : p).replace(/^(\.\/)+/, ''))
  }

  export function add(shell = usual()) {
    if (!shell) { onerror('No shell was found on this computer.'); return }
    const key = ++next
    tabs = [...tabs, { key, shell, title: '', ended: null }]
    active = key
  }

  /** Runs a job in a tab of its own, or in its slot's. Settles when it has ended; null if it never ran. */
  export async function run(job: Job): Promise<Ended | null> {
    const old = job.slot ? tabs.findIndex((t) => t.job?.slot === job.slot) : -1
    if (old >= 0 && tabs[old].ended === null) {
      active = tabs[old].key
      await focus()
      warning = `${job.title} is still running. Press Stop, then run it again.`
      return null
    }
    return new Promise((done) => {
      said = '' // or the same ending twice is announced once
      const key = ++next, tab = { key, shell: job.title, title: '', ended: null, job, done }
      tabs = old >= 0 ? tabs.with(old, tab) : [...tabs, tab]
      active = key
    })
  }

  // Ctrl+C, as each system reports it.
  const how = (code: number) => (code === 0 ? 'done' : code === 130 || code === 3221225786 ? 'stopped' : 'failed')

  // Runs once for each tab's own element.
  function mount(node: HTMLElement, key: number) {
    let gone = false, term: Term | undefined
    const { shell, job, done } = tabs.find((t) => t.key === key)!
    import('./term').then(({ start }) => {
      if (gone) return
      return start(node, {
        shell, job, windows: setup.windows, scale, find, onfile, onerror,
        ontitle: (title) => set(key, { title }),
        onsearch: () => showFind(),
        onexit: (code) => {
          if (gone) return
          if (job) {
            const text = term?.text() ?? ''
            set(key, { ended: code })
            const end = { done: 'Finished.', stopped: 'Stopped.', failed: `Failed (code ${code}).` }[how(code)]
            term?.note(end)
            said = `${shell}: ${end}`
            done?.({ code, text })
            return
          }
          if (code === 0) { drop(key); return }
          set(key, { ended: code })
          term?.note(`${shell} ended with code ${code}. Close this tab, or open a new one.`)
        },
      }).then((t) => {
        if (gone) return t.stop()
        term = t
        set(key, { term: t })
        if (active === key && shown) t.focus()
      })
    }).catch((e) => { onerror(e); drop(key) })
    return { destroy() { gone = true; term?.stop(); done?.(null) } }
  }

  function drop(key: number) {
    const i = tabs.findIndex((t) => t.key === key), had = !!box?.contains(document.activeElement)
    if (i < 0) return
    tabs = tabs.filter((t) => t.key !== key)
    warning = ''; warned = 0
    if (active === key) active = (tabs[i] ?? tabs[i - 1])?.key ?? 0
    if (!tabs.length) onhide()
    else if (had) focus()
  }

  // The first press on a tab that is still running something says so; the second ends it.
  async function close(key: number) {
    const t = tabs.find((t) => t.key === key)
    if (t?.term && t.ended === null && warned !== key) {
      const busy = (await api.terminalBusy().catch(() => [])).filter((b) => b.id === t.term!.id)
      if (busy.length) { warned = key; warning = `${names(busy)} is still running here. Close the tab again to end it.`; return }
    }
    drop(key)
  }
  /** Closes the tab in front if the keyboard is in it and its program has ended. */
  export function closeEnded() {
    const t = tabs.find((t) => t.key === active)
    if (!t || t.ended === null || !box?.contains(document.activeElement)) return false
    drop(t.key)
    return true
  }
  const names = (b: { name: string }[]) => [...new Set(b.map((x) => x.name))].join(', ')

  export async function focus() { await tick(); tabs.find((t) => t.key === active)?.term?.focus() }
  export const focused = () => !!box?.contains(document.activeElement)
  export const count = () => tabs.length

  $effect(() => { void active; if (shown) { warning = ''; warned = 0; finding = false; untrack(focus) } })
  $effect(() => { const s = scale; for (const t of tabs) t.term?.scale(s) })
  onDestroy(() => (tabs = []))

  async function showFind() { finding = true; await tick(); (box?.querySelector('.find input') as HTMLInputElement)?.select() }
  function look(back = false) { missed = !!query && !now?.term?.find(query, back) }
  function endFind() { finding = false; now?.term?.unfind(); focus() }

  // The panel's height, kept between runs. It never covers the whole page.
  let height = $state(Number(read('orbis-terminal-height')) || 300)
  const grow = (to: number) => { height = Math.round(Math.max(120, Math.min(to, innerHeight - 200))); store('orbis-terminal-height', String(height)) }
  function resize(e: PointerEvent) {
    const bar = e.currentTarget as HTMLElement, from = e.clientY, was = box!.clientHeight
    bar.setPointerCapture(e.pointerId)
    const move = (m: PointerEvent) => grow(was + from - m.clientY)
    bar.addEventListener('pointermove', move)
    bar.addEventListener('lostpointercapture', () => bar.removeEventListener('pointermove', move), { once: true })
  }
  function tabKeys(e: KeyboardEvent, i: number) {
    const to = e.key === 'ArrowRight' ? i + 1 : e.key === 'ArrowLeft' ? i - 1 : null
    if (to === null) { if (e.key === 'Delete') { e.preventDefault(); close(tabs[i].key) } return }
    e.preventDefault()
    ;(e.currentTarget as HTMLElement).parentElement!.parentElement!.querySelectorAll<HTMLElement>('[role=tab]')[(to + tabs.length) % tabs.length]?.focus()
  }
</script>

<section class="terminal" class:hidden={!shown} class:aside aria-label="Terminal" bind:this={box} style={aside ? `flex:${1 - share} 1 0` : `height:${height}px`}>
  {#if !aside}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div class="edge" role="separator" aria-orientation="horizontal" aria-label="Terminal height" aria-valuenow={height} tabindex="0" onpointerdown={resize}
    onkeydown={(e) => { const by = e.key === 'ArrowUp' ? 24 : e.key === 'ArrowDown' ? -24 : 0; if (by) { e.preventDefault(); grow(height + by) } }}></div>
  {/if}
  <header>
    <div class="tabs" role="tablist" aria-label="Terminals">
      {#each tabs as t, i (t.key)}
        <div class="tab" class:on={t.key === active} title={t.title || t.shell}>
          <button role="tab" aria-selected={t.key === active} tabindex={t.key === active ? 0 : -1} onclick={() => { active = t.key; focus() }} onkeydown={(e) => tabKeys(e, i)}
            onauxclick={(e) => { if (e.button === 1) { e.preventDefault(); close(t.key) } }}><span class="name">{t.shell}</span>{t.ended === null ? '' : t.job ? ` (${how(t.ended)})` : ' (ended)'}</button>
          <button class="x" aria-label="Close {t.shell}" onclick={() => close(t.key)}><Icon name="close" /></button>
        </div>
      {/each}
    </div>
    <button class="icon" aria-label="New terminal" title="New terminal" onclick={() => add()}><Icon name="plus" /></button>
    {#if setup.shells.length > 1}
      <div class="which">
        <button class="icon" aria-label="Choose a shell" title="Choose a shell" aria-haspopup="menu" aria-expanded={choosing} onclick={() => (choosing = !choosing)}><Icon name="updown" /></button>
        {#if choosing}
          <div class="menu" role="menu" aria-label="Shells" use:menu={() => (choosing = false)}>
            {#each setup.shells as s (s.name)}
              <button role="menuitem" onclick={() => { choosing = false; store('orbis-shell', s.name); add(s.name) }}>{s.name}</button>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
    <AgentMenu />
    <span class="gap"></span>
    {#if finding}
      <div class="find">
        <input aria-label="Find in the terminal" placeholder="Find" bind:value={query} oninput={() => look(true)} aria-invalid={missed}
          onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); look(!e.shiftKey) } else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); endFind() } }} />
        {#if missed}<span role="status">Not found</span>{/if}
      </div>
    {/if}
    <button class="icon" aria-label="Find in the terminal" title="Find in the terminal" aria-pressed={finding} onclick={() => (finding ? endFind() : showFind())}><Icon name="search" /></button>
    <button class="icon" class:down={aside} aria-label={aside ? 'Move the terminal to the bottom' : 'Move the terminal to the side'} title={aside ? 'Move to the bottom' : 'Move to the side'} onclick={onmove}><Icon name="split" /></button>
    <button class="icon" aria-label="Hide the terminal" title="Hide the terminal (Ctrl `)" onclick={onhide}><Icon name="close" /></button>
  </header>
  <span class="sr" role="status">{said}</span>
  {#if now?.job}
    <div class="ran">
      <code>{typed(now.job.words)}</code>
      {#if now.job.note}<span>{now.job.note}</span>{/if}
      {#if now.ended === null && now.term}<button onclick={() => now.term?.stopJob()}>Stop</button>{/if}
    </div>
  {/if}
  {#if warning}<p role="alert">{warning}</p>{/if}
  <!-- Going back to the terminal answers the warning. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="screens" onpointerdown={() => { warning = ''; warned = 0 }} onkeydowncapture={() => { warning = ''; warned = 0 }}>
    {#each tabs as t (t.key)}
      <div class="screen" class:off={t.key !== active} role="tabpanel" aria-label={t.shell} use:mount={t.key}></div>
    {/each}
  </div>
</section>

<style>
  .terminal { position: relative; display: flex; flex: none; flex-direction: column; max-height: min(75%, 100% - 220px); min-height: 0; border-top: 1px solid var(--line); background: var(--term); }
  .aside { order: 2; max-height: none; min-width: min(220px, 50%); border-top: 0; }
  .aside header { flex-wrap: wrap; height: auto; min-height: 48px; }
  .hidden { display: none; }
  .down :global(svg) { transform: rotate(90deg); }
  .edge { position: absolute; z-index: 2; top: -4px; left: 0; right: 0; height: 8px; cursor: row-resize; touch-action: none; }
  .edge:hover, .edge:focus-visible { background: var(--soft); outline: none; }
  header { display: flex; flex: none; align-items: center; gap: 2px; height: 38px; padding: 0 8px 0 14px; font-size: 14.5px; color: var(--ink-2); }
  .tabs { display: flex; min-width: 0; overflow-x: auto; scrollbar-width: none; gap: 2px; }
  .tab { display: flex; flex: none; align-items: center; border-radius: 8px; }
  .tab.on { background: var(--sheet-2); color: var(--ink); }
  .tab button { padding: 4px 4px 4px 11px; }
  .tab button:hover { background: none; }
  .tab .x { display: flex; padding: 5px; opacity: .6; }
  .tab .x:hover, .tab .x:focus-visible { opacity: 1; }
  .tab .x :global(svg) { width: 13px; height: 13px; }
  .icon { display: flex; flex: none; padding: 6px; }
  .which { position: relative; }
  .menu { position: absolute; z-index: 5; top: 34px; left: 0; display: grid; min-width: 180px; padding: 6px; border-radius: 12px; background: var(--sheet-2); color: var(--ink); box-shadow: 0 10px 34px #17122b55; }
  .menu button { text-align: left; }
  .menu button:hover, .menu button:focus { background: var(--mark); }
  .gap { flex: 1; }
  .find { display: flex; align-items: center; gap: 8px; }
  .find input { width: 180px; padding: 2px 9px; }
  p { flex: none; margin: 0; padding: 3px 14px 5px; font-size: 14.5px; color: var(--danger); }
  .tab .name { display: inline-block; max-width: 220px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; vertical-align: bottom; }
  .ran { display: flex; flex: none; align-items: flex-start; gap: 10px; padding: 0 14px 5px; }
  .ran code { flex: 1; min-width: 0; max-height: 3em; overflow: auto; color: var(--ink-3); font: 13px/1.5 var(--mono); overflow-wrap: anywhere; }
  .ran span { flex: none; max-width: 50%; font-size: 13px; color: var(--ink-2); }
  .ran button { flex: none; padding: 0 10px; border: 1px solid var(--line); font-size: 14px; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .screens { position: relative; flex: 1; min-height: 0; }
  .screen { position: absolute; inset: 0 6px 8px 14px; }
  .off { visibility: hidden; }
</style>
