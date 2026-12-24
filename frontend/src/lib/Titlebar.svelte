<script lang="ts">
  import { tick } from 'svelte'
  import { isTauri } from '@tauri-apps/api/core'
  import { getCurrentWindow } from '@tauri-apps/api/window'
  import type { Card } from './api'
  import Icon from './Icon.svelte'
  import Logo from './Logo.svelte'
  import { menu } from './menu'
  import { os } from './platform'

  let { tabs, current, other, home, onbeside, ondrag, ondrop, cards, onhome, onselect, onclose, canBack, canForward, onstep }: {
    tabs: string[]; current: string | null; home: boolean; cards: Card[]
    other: string | null // the file on the side that isn't active
    onbeside: (p: string) => void
    ondrag: (x: number, y: number) => void; ondrop: (p: string | null) => void // a tab over the page; null: called off
    onhome: () => void; onselect: (p: string) => void; onclose: (p: string) => void
    canBack: boolean; canForward: boolean; onstep: (by: 1 | -1) => void
  } = $props()

  const byPath = $derived(new Map(cards.map((c) => [c.path, c])))
  const active = $derived(home ? null : current)
  let strip = $state<HTMLDivElement>()
  $effect(() => {
    void [active, tabs.length]
    tick().then(() => strip?.querySelector('[aria-selected="true"]')?.parentElement?.scrollIntoView({ block: 'nearest', inline: 'nearest' }))
  })

  // Drag a tab to a side of the page. Pointer events, as in Sidebar: the window's own file drop stops HTML5 drag and drop.
  let drag = $state<{ path: string; x: number; y: number } | null>(null)
  function press(e: PointerEvent, path: string) {
    if (e.button !== 0 || e.pointerType === 'touch') return
    const tab = e.currentTarget as HTMLElement, id = e.pointerId, x0 = e.clientX, y0 = e.clientY
    let off = false
    const move = (ev: PointerEvent) => {
      if (!ev.buttons) return end(ev) // released where it couldn't be seen
      if (off || (!drag && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 6)) return
      if (!drag) tab.setPointerCapture(id) // a web page would swallow the moves over it
      drag = { path, x: ev.clientX, y: ev.clientY }
      ondrag(ev.clientX, ev.clientY)
    }
    const end = (ev: Event) => {
      const started = !!drag, to = ev as PointerEvent
      window.removeEventListener('pointermove', move)
      window.removeEventListener('pointerup', end)
      window.removeEventListener('pointercancel', end)
      window.removeEventListener('keydown', escape, true)
      drag = null
      if (!started && !off) return
      // The release of a drag is not a click, unless the hand only slipped and is still on the tab.
      const b = tab.getBoundingClientRect()
      if (started && ev.type === 'pointerup' && to.clientX >= b.left && to.clientX <= b.right && to.clientY >= b.top && to.clientY <= b.bottom) { ondrop(null); return }
      const swallow = (c: Event) => { c.stopPropagation(); c.preventDefault() }
      window.addEventListener('click', swallow, true)
      setTimeout(() => window.removeEventListener('click', swallow, true))
      if (started) ondrop(ev.type === 'pointerup' ? path : null)
    }
    const escape = (ev: KeyboardEvent) => {
      if (ev.key !== 'Escape' || !drag) return
      ev.preventDefault(); ev.stopPropagation()
      off = true; drag = null; ondrop(null)
    }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', end)
    window.addEventListener('pointercancel', end)
    window.addEventListener('keydown', escape, true)
  }

  let asked = $state<{ path: string; x: number; y: number } | null>(null) // the tab whose menu is open
  const pick = (act: (p: string) => void) => () => { const p = asked!.path; asked = null; act(p) }

  function keys(e: KeyboardEvent) {
    const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
    if (!step) return
    const all = [...(e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('[role="tab"]')]
    all.at((all.indexOf(document.activeElement as HTMLElement) + step) % all.length)?.focus()
    e.preventDefault()
  }

  // The window has no frame on Windows. Dragging and double-click to maximise come from data-tauri-drag-region.
  const win = (action: 'minimize' | 'toggleMaximize' | 'close') => { if (isTauri()) getCurrentWindow()[action]() }
</script>

<header class:mac={os === 'mac'} data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region><Logo /><span data-tauri-drag-region>Orbis</span>
    <div class="nav">
      <button class="back" aria-label="Back" title="Back ({os === 'mac' ? '⌘ [' : 'Alt+Left'})" disabled={!canBack} onclick={() => onstep(-1)}><Icon name="chevron" /></button>
      <button aria-label="Forward" title="Forward ({os === 'mac' ? '⌘ ]' : 'Alt+Right'})" disabled={!canForward} onclick={() => onstep(1)}><Icon name="chevron" /></button>
    </div>
  </div>
  <div class="top" data-tauri-drag-region>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="strip" role="tablist" aria-label="Open documents" tabindex="-1" bind:this={strip} onkeydown={keys}
      onwheel={(e) => { strip!.scrollLeft += e.deltaY + e.deltaX }}>
      <div class="tab first" class:on={home} role="presentation">
        <button role="tab" aria-selected={home} tabindex={home ? 0 : -1} onclick={onhome}>Home</button>
      </div>
      {#each tabs as p (p)}
        {@const c = byPath.get(p)}
        <div class="tab" class:on={p === active} class:shown={p === other} role="presentation"
          oncontextmenu={(e) => { e.preventDefault(); asked = { path: p, x: Math.min(e.clientX, innerWidth - 210), y: e.clientY } }}
          onauxclick={(e) => { if (e.button === 1) { e.preventDefault(); onclose(p) } }}
          onmousedown={(e) => { if (e.button === 1) e.preventDefault() }}>
          <button role="tab" aria-selected={p === active} tabindex={p === active ? 0 : -1} title={c ? `${c.title}\n${p}` : p} onclick={() => onselect(p)} onpointerdown={(e) => press(e, p)}>
            <Icon name={(c?.type as any) || 'file'} /><span>{c?.title ?? p.split('/').pop()}</span>
          </button>
          <button class="x" aria-label="Close {c?.title ?? p}" title="Close (Ctrl+W)" onclick={() => onclose(p)}><Icon name="close" /></button>
        </div>
      {/each}
    </div>
    <div class="sp" data-tauri-drag-region></div>
    {#if os === 'windows'}
      <div class="win">
        <button aria-label="Minimise" onclick={() => win('minimize')}><svg viewBox="0 0 12 12"><path d="M1 6h10" /></svg></button>
        <button aria-label="Maximise or restore" onclick={() => win('toggleMaximize')}><svg viewBox="0 0 12 12"><path d="M1.5 1.5h9v9h-9z" /></svg></button>
        <button class="shut" aria-label="Close window" onclick={() => win('close')}><svg viewBox="0 0 12 12"><path d="m1 1 10 10M11 1 1 11" /></svg></button>
      </div>
    {/if}
  </div>
</header>

{#if asked}
  <div class="menu" role="menu" aria-label="Tab" style="left:{asked.x}px; top:{asked.y}px" use:menu={() => (asked = null)}>
    <button role="menuitem" onclick={pick(onbeside)}><Icon name="split" />Open to the side</button>
    <button role="menuitem" onclick={pick(onclose)}><Icon name="close" />Close</button>
  </div>
{/if}
{#if drag}<div class="ghost" style="left:{drag.x + 10}px; top:{drag.y + 12}px">{byPath.get(drag.path)?.title ?? drag.path}</div>{/if}

<style>
  header { display: grid; grid-template-columns: var(--side) minmax(0, 1fr); grid-column: 1 / -1; min-width: 0; user-select: none; }
  .brand { display: flex; align-items: center; gap: 9px; padding: 0 14px; font-weight: 700; font-size: 19px; }
  .mac .brand { padding-left: 78px; }
  .brand :global(svg) { flex: none; pointer-events: none; }
  .nav { display: flex; margin-left: auto; }
  .nav button { display: grid; place-items: center; width: 26px; height: 28px; padding: 0; border-radius: 6px; }
  .nav button:hover:not(:disabled) { background: var(--chrome-3); }
  .nav button:disabled { opacity: .3; cursor: default; }
  .back :global(.i) { transform: rotate(180deg); }
  @media (max-width: 900px) { .mac .brand > span { display: none; } }
  .top { display: flex; align-items: flex-end; gap: 4px; padding-right: 8px; min-width: 0; }
  .strip { display: flex; gap: 4px; min-width: 0; overflow-x: auto; scrollbar-width: none; flex: 0 1 auto; padding-top: 4px; }
  .strip:focus { outline: none; }
  .tab { display: flex; align-items: center; flex: 0 1 190px; min-width: 112px; width: max-content; height: 37px; border-radius: 10px 10px 0 0; color: var(--ink-2); }
  .tab.first { flex: none; min-width: 0; }
  .tab.on { background: var(--sheet); color: var(--ink); }
  .tab.shown { background: color-mix(in srgb, var(--sheet) 55%, transparent); color: var(--ink); }
  .tab:not(.on):hover { background: var(--chrome-3); }
  .tab button[role="tab"] { display: flex; align-items: center; gap: 8px; flex: 1; min-width: 0; height: 100%; padding: 0 4px 0 14px; font-weight: 600; font-size: 15px; white-space: nowrap; background: none; color: inherit; border-radius: inherit; }
  .first button[role="tab"] { padding-right: 14px; }
  .tab button[role="tab"]:focus-visible { outline-offset: -3px; }
  .tab span { overflow: hidden; text-overflow: ellipsis; }
  .x { flex: none; display: grid; place-items: center; width: 22px; height: 22px; margin-right: 6px; padding: 0; border-radius: 6px; opacity: 0; }
  .x :global(.i) { width: 13px; height: 13px; }
  .tab:hover .x, .tab.on .x, .x:focus-visible { opacity: 1; }
  .x:hover { background: var(--chrome-3); }
  .menu { position: fixed; z-index: 30; display: grid; min-width: 180px; padding: 6px; border-radius: 12px; background: var(--sheet); color: var(--ink); box-shadow: 0 10px 34px #17122b55; }
  .menu button { display: flex; align-items: center; gap: 9px; text-align: left; }
  .menu button:hover, .menu button:focus { background: var(--sheet-2); }
  .ghost { position: fixed; z-index: 50; max-width: 220px; padding: 6px 12px; border-radius: 10px; background: var(--btn); color: var(--btn-ink); font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; pointer-events: none; }
  .sp { flex: 1; min-width: 40px; align-self: stretch; }
  .win { display: flex; gap: 2px; align-self: center; flex: none; }
  .win button { width: 34px; height: 28px; display: grid; place-items: center; padding: 0; border-radius: 6px; }
  .win button:hover { background: var(--chrome-3); }
  .win .shut:hover { background: #B3261E; color: #fff; }
  .win svg { width: 11px; height: 11px; stroke: currentColor; fill: none; stroke-width: 1.4; }
</style>
