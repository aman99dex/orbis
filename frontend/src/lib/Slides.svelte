<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import * as api from './api'
  import { fixRefs, enhance } from './md'
  import { fit, pages, portable } from './present'
  import { themeOf, themes, withTheme } from './deck'
  import SlideView from './SlideView.svelte'

  let { doc, onclose }: { doc: api.Doc; onclose: () => void } = $props()

  const isHTML = $derived(/\.html?$/i.test(doc.card.path))
  const deck = $derived(isHTML ? [] : pages(doc.content))
  const theme = $derived(isHTML ? '' : themeOf(doc.content))
  let i = $state(0)
  let shown = $state(0) // steps revealed on this slide
  let dir = $state(1)
  let black = $state(false)
  let overview = $state(false)
  let help = $state(false)
  let notes = $state(false)
  let tool = $state<'' | 'laser' | 'pen'>('')
  let typed = $state('')
  let problem = $state('')
  let transition = $state(read('orbis-transition') || 'fade')
  let busy = $state(true) // the pointer moved lately
  let pointer = $state({ x: -99, y: -99 })
  let strokes = $state<Record<number, string[]>>({})
  let root: HTMLDivElement
  let exit = $state<HTMLButtonElement>()
  let stage = $state<HTMLDivElement>()
  let slideEl = $state<HTMLDivElement>()

  const last = $derived(Math.max(0, deck.length - 1))
  const page = $derived(deck[Math.min(i, last)])

  function read(key: string) {
    try { return localStorage.getItem(key) || '' } catch { return '' }
  }

  const refit = () => { if (stage && slideEl) fit(stage, slideEl) }
  $effect(() => {
    void i; void page?.html
    if (!slideEl) return
    fixRefs(slideEl, doc.card.path)
    for (const img of slideEl.querySelectorAll('img')) img.onload = refit
    enhance(slideEl).then(refit)
    tick().then(() => { refit(); if (stage) stage.scrollTop = 0 })
  })
  $effect(() => {
    void page?.html
    slideEl?.querySelectorAll('.step').forEach((e, k) => e.classList.toggle('pending', k >= shown))
  })

  function go(n: number, atEnd = false) {
    n = Math.max(0, Math.min(n, last))
    dir = n < i ? -1 : 1
    if (n !== i) { i = n; shown = atEnd ? (deck[n]?.steps ?? 0) : 0 }
  }
  function forward() {
    if (shown < (page?.steps ?? 0)) shown++
    else go(i + 1)
  }
  function back() {
    if (shown > 0) shown--
    else go(i - 1, true)
  }
  // Down, Page Down and Space read the rest of a tall slide before moving on.
  function scroll(d: 1 | -1) {
    if (!stage) return false
    const room = d > 0 ? stage.scrollHeight - stage.clientHeight - stage.scrollTop : stage.scrollTop
    if (room < 2) return false
    stage.scrollBy({ top: d * stage.clientHeight * 0.8 })
    return true
  }

  async function showOverview() {
    overview = !overview
    await tick()
    ;(overview ? root.querySelector<HTMLElement>('.grid [aria-current]') : root)?.focus()
  }

  // The presenter window when there is one (or `anyway`), else the notes over the slide.
  async function speaker(anyway: boolean) {
    try {
      if (await api.presenter(true, anyway)) notes = false
      else notes = !notes
    } catch (e) { problem = String(e) }
  }

  /** One key press, from this keyboard or the presenter window. False if it means nothing here. */
  function act(key: string, shift = false): boolean {
    if (help) { help = false; return true }
    if (/^\d$/.test(key)) { typed = (typed + key).slice(-4); return true }
    const number = typed
    typed = ''
    if (key === 'Enter') { if (number) go(Number(number) - 1); else forward() }
    else if (key === 'Escape') {
      if (overview) showOverview()
      else if (black || notes || tool) { black = notes = false; tool = '' }
      else if (!number) onclose()
    } else if (black && ['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp', 'PageDown', 'PageUp', ' '].includes(key)) black = false
    else if (key === 'ArrowRight') forward()
    else if (key === 'ArrowLeft') back()
    else if (key === 'ArrowDown' || key === 'PageDown' || key === ' ') { if (!scroll(1)) forward() }
    else if (key === 'ArrowUp' || key === 'PageUp') { if (!scroll(-1)) back() }
    else if (key === 'Home') go(0)
    else if (key === 'End') go(last)
    else {
      const k = key.toLowerCase()
      if (k === 'b' || k === '.') black = !black
      else if (k === 'l') tool = tool === 'laser' ? '' : 'laser'
      else if (k === 'p') tool = tool === 'pen' ? '' : 'pen'
      else if (k === 'c') strokes[i] = []
      else if (k === 'o') showOverview()
      else if (k === 's') speaker(shift)
      else if (k === '?') help = true
      else return false
    }
    return true
  }

  function keydown(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey) return
    if (e.key === 'F5') { e.preventDefault(); return }
    if (isHTML) { if (e.key === 'Escape') onclose(); return }
    const t = e.target as HTMLElement
    // The controls keep their own keys.
    if (t.tagName === 'SELECT' && e.key !== 'Escape') return
    if (t.closest('.bar, .grid') && (e.key === ' ' || e.key === 'Enter') && !typed) return
    if (overview) {
      const all = [...root.querySelectorAll<HTMLElement>('.grid > button')], at = all.indexOf(t)
      const by = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: 4, ArrowUp: -4 }[e.key]
      if (by) { e.preventDefault(); all[Math.max(0, Math.min(at + by, all.length - 1))]?.focus() }
      else if (e.key === 'Escape' || e.key.toLowerCase() === 'o') { e.preventDefault(); showOverview() }
      return
    }
    if (act(e.key, e.shiftKey)) e.preventDefault()
  }

  let idle = 0
  function moved(e: PointerEvent) {
    pointer = { x: e.clientX, y: e.clientY }
    busy = true
    clearTimeout(idle)
    idle = window.setTimeout(() => (busy = false), 2500)
  }

  function draw(e: PointerEvent) {
    strokes[i] ??= []
    const list = strokes[i] // read back: `??=` would give the array, not its reactive proxy
    if (e.type === 'pointerdown') {
      ;(e.currentTarget as Element).setPointerCapture(e.pointerId)
      list.push(`M${e.clientX} ${e.clientY}h0`)
    } else if (e.buttons & 1 && list.length) list[list.length - 1] += `L${e.clientX} ${e.clientY}`
  }

  // The theme lives in the note's frontmatter, so it travels with the file.
  async function setTheme(id: string) {
    problem = ''
    try {
      const content = withTheme(doc.content, id)
      const revision = await api.saveContent(doc.card.path, content, doc.revision)
      doc.content = content
      doc.revision = revision
    } catch (e) { problem = `The theme wasn't saved: ${e}` }
    root.focus()
  }
  /** A link in the notes would replace the whole app. */
  const stayPut = (e: MouseEvent) => { if ((e.target as Element).closest('a')) e.preventDefault() }

  function setTransition(value: string) {
    transition = value
    try { localStorage.setItem('orbis-transition', value) } catch {}
    root.focus()
  }

  // The presenter window: this one stays in charge, the other sends keys and shows what it is told.
  let talk: BroadcastChannel | undefined
  let watching = $state(false)
  const tell = () => talk?.postMessage({ t: 'state', i, shown, black })
  $effect(() => { void i; void shown; void black; tell() })
  $effect(() => {
    const d = deck, t = theme
    if (!watching) return
    untrack(async () => {
      talk?.postMessage({ t: 'deck', pages: await portable(d, doc.card.path), theme: t, title: doc.card.title })
      tell()
    })
  })

  onMount(() => {
    api.setFullscreen(true).catch(() => {})
    if (isHTML) exit?.focus() // keys start here, not in the page's frame
    else {
      root.focus()
      talk = new BroadcastChannel('orbis-talk')
      talk.onmessage = ({ data }) => {
        if (data.t === 'hello') {
          if (!watching) watching = true
          else portable(deck, doc.card.path).then((p) => { talk?.postMessage({ t: 'deck', pages: p, theme, title: doc.card.title }); tell() })
        } else if (data.t === 'key') act(data.key)
      }
    }
    window.addEventListener('keydown', keydown)
    window.addEventListener('resize', refit)
    return () => {
      window.removeEventListener('keydown', keydown)
      window.removeEventListener('resize', refit)
      clearTimeout(idle)
      talk?.postMessage({ t: 'end' })
      talk?.close()
      talk = undefined
      api.presenter(false).catch(() => {}).then(() => api.setFullscreen(false)).catch(() => {})
    }
  })

  function click(e: MouseEvent) {
    if ((e.target as HTMLElement).closest('a, button, summary, input')) e.preventDefault() // nothing navigates away mid-talk
    else forward()
  }

  const keys = [
    ['→ Space Page Down', 'Next'], ['← Page Up', 'Back'], ['Home, End', 'First, last slide'], ['number, Enter', 'Go to that slide'],
    ['O', 'Overview'], ['B or .', 'Black screen'], ['L', 'Laser pointer'], ['P, then C', 'Draw, clear'],
    ['S', 'Speaker notes or presenter view'], ['Note:', 'Start a slide’s last paragraph with this to add notes'], ['Shift S', 'Presenter window on this screen'], ['?', 'These keys'], ['Esc', 'Close, then exit'],
  ]
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class={['deck', 't-' + transition, { idle: !busy && !isHTML, laser: tool === 'laser' }]} data-deck={theme || undefined}
  role="dialog" aria-modal="true" aria-label="Presentation" tabindex="-1" bind:this={root} onpointermove={moved}>
  {#if isHTML}
    <iframe title={doc.card.title} src={api.vaultURL(doc.card.path)} sandbox="allow-scripts allow-popups allow-forms allow-modals"></iframe>
    <button class="close" bind:this={exit} onclick={onclose}>Exit <kbd>Esc</kbd></button>
  {:else}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="stage" bind:this={stage} onclick={click}>
      {#key i}
        <div class="slide prose layout-{page?.layout}" style="--from: {dir * 40}px" bind:this={slideEl} aria-live="polite">{@html page?.html ?? ''}</div>
      {/key}
    </div>
    <svg class={['ink', { on: tool === 'pen' }]} aria-hidden="true" onpointerdown={draw} onpointermove={draw}>
      {#each strokes[i] ?? [] as d, n (n)}<path {d} />{/each}
    </svg>
    <div class="progress" style="width: {deck.length ? ((i + 1) / deck.length) * 100 : 0}%"></div>
    <span class="count">{deck.length ? i + 1 : 0} / {deck.length}</span>
    {#if tool === 'laser'}<span class="dot-laser" style="left: {pointer.x}px; top: {pointer.y}px"></span>{/if}
    {#if typed}<p class="typed" role="status">Go to slide {typed}, then Enter</p>{/if}
    {#if problem}<p class="typed" role="alert">{problem}</p>{/if}
    {#if notes}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <section class="notes" aria-label="Speaker notes" onclick={stayPut}>
        {#if page?.notes}{@html page.notes}{:else}<p>No notes on this slide. Add a last paragraph starting with Note:</p>{/if}
      </section>
    {/if}
    {#if black}<!-- svelte-ignore a11y_click_events_have_key_events --><div class="black" onclick={() => (black = false)}></div>{/if}
    {#if overview}
      <div class="grid" role="group" aria-label="All slides">
        {#each deck as p, n (n)}
          <button aria-label="Slide {n + 1}" aria-current={n === i ? 'true' : undefined} onclick={() => { go(n); showOverview() }}>
            <SlideView page={p} {theme} from={doc.card.path} />
            <span>{n + 1}</span>
          </button>
        {/each}
      </div>
    {/if}
    {#if help}
      <div class="help" role="group" aria-label="Keys">
        <dl>{#each keys as [k, what] (k)}<dt><kbd>{k}</kbd></dt><dd>{what}</dd>{/each}</dl>
        <button onclick={() => { help = false; root.focus() }}>Close</button>
      </div>
    {/if}
    <div class={['bar', { show: busy }]} role="toolbar" aria-label="Presentation controls">
      <button aria-label="Back" onclick={back}>←</button>
      <button aria-label="Next" onclick={forward}>→</button>
      <button aria-pressed={overview} onclick={showOverview}>Overview</button>
      <button aria-pressed={tool === 'laser'} onclick={() => act('l')}>Laser</button>
      <button aria-pressed={tool === 'pen'} onclick={() => act('p')}>Pen</button>
      {#if strokes[i]?.length}<button onclick={() => act('c')}>Clear</button>{/if}
      <button aria-pressed={black} onclick={() => act('b')}>Black</button>
      <button aria-pressed={notes} onclick={() => speaker(false)}>Notes</button>
      <select aria-label="Theme" value={theme} onchange={(e) => setTheme(e.currentTarget.value)}>
        {#each themes as t (t.id)}<option value={t.id}>{t.id ? t.name : 'Theme: same as app'}</option>{/each}
      </select>
      <select aria-label="Transition" value={transition} onchange={(e) => setTransition(e.currentTarget.value)}>
        <option value="none">No transition</option><option value="fade">Fade</option><option value="slide">Slide</option>
      </select>
      <button aria-label="Keys" onclick={() => (help = !help)}>?</button>
      <button onclick={onclose}>Exit <kbd>Esc</kbd></button>
    </div>
  {/if}
</div>

<style>
  .deck { position: fixed; inset: 0; z-index: 10; background: var(--sheet); color: var(--ink); outline: none; }
  .deck.idle, .deck.idle :global(*), .deck.laser, .deck.laser :global(*) { cursor: none; }
  iframe { position: absolute; inset: 0; width: 100%; height: 100%; border: 0; background: #fff; }
  .stage { position: absolute; inset: 0; display: flex; overflow-x: hidden; overflow-y: auto; }
  .t-fade .stage > .slide { animation: fade .25s ease-out; }
  .t-slide .stage > .slide { animation: slide .25s ease-out; }
  @keyframes fade { from { opacity: 0; } }
  @keyframes slide { from { opacity: 0; transform: translateX(var(--from)); } }
  .ink { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; fill: none; stroke: var(--agent); stroke-width: 4; stroke-linecap: round; stroke-linejoin: round; }
  .ink.on { pointer-events: auto; cursor: crosshair; touch-action: none; }
  .progress { position: absolute; left: 0; bottom: 0; height: 5px; background: var(--agent); transition: width .2s; }
  .count { position: absolute; right: 24px; bottom: 16px; color: var(--ink-2); font-size: 16px; font-variant-numeric: tabular-nums; }
  .dot-laser { position: fixed; z-index: 3; width: 16px; height: 16px; margin: -8px; border-radius: 50%; background: var(--danger); box-shadow: 0 0 10px 4px var(--danger); pointer-events: none; }
  .typed { position: absolute; top: 16px; left: 50%; translate: -50%; margin: 0; padding: 6px 14px; border-radius: 8px; background: var(--sheet-2); }
  .notes { position: absolute; right: 16px; bottom: 72px; width: min(420px, 60vw); max-height: 40vh; overflow: auto; padding: 4px 16px; border: 1.5px solid var(--line); border-radius: 12px; background: var(--sheet-2); font-size: 18px; }
  .black { position: absolute; inset: 0; z-index: 2; background: #000; }
  .grid { position: absolute; inset: 0; z-index: 1; display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); align-content: start; gap: 14px; padding: 20px 20px 90px; overflow: auto; background: var(--sheet-2); }
  .grid button { padding: 6px; border: 2px solid transparent; }
  .grid button[aria-current] { border-color: var(--agent); }
  .grid span { font-size: 14px; color: var(--ink-2); }
  .help { position: absolute; z-index: 4; inset: 0; margin: auto; width: min(440px, calc(100% - 32px)); height: max-content; max-height: calc(100% - 32px); overflow: auto; padding: 18px 22px; border: 1.5px solid var(--line); border-radius: 14px; background: var(--sheet); }
  .help dl { display: grid; grid-template-columns: auto 1fr; gap: 6px 18px; margin: 0 0 12px; }
  .help dd { margin: 0; }
  .bar { position: absolute; z-index: 3; left: 50%; bottom: 16px; translate: -50%; display: flex; flex-wrap: wrap; justify-content: center; align-items: center; gap: 2px; width: max-content; max-width: calc(100% - 24px); padding: 5px; border: 1.5px solid var(--line); border-radius: 12px; background: var(--sheet); font-size: 15px; opacity: 0; pointer-events: none; transition: opacity .2s; }
  .bar.show, .bar:focus-within { opacity: 1; pointer-events: auto; }
  select { background: var(--sheet); border: 1.5px solid var(--line); border-radius: 8px; padding: 4px 6px; }
  .close { position: absolute; top: 12px; right: 16px; color: var(--ink); background: var(--sheet); border: 1.5px solid var(--line); } /* stays visible over any page */
</style>
