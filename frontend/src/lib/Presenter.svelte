<script lang="ts">
  // The speaker's window. It holds no notes of its own and can call nothing: the main window
  // sends the slides over a BroadcastChannel and gets key presses back.
  import { onMount } from 'svelte'
  import SlideView from './SlideView.svelte'
  import type { Page } from './present'

  let deck = $state.raw<Page[]>([])
  let theme = $state('')
  let title = $state('')
  let i = $state(0)
  let shown = $state(0)
  let black = $state(false)
  let size = $state(Number(read('orbis-notes-size')) || 22)
  let now = $state(Date.now())
  let banked = $state(0) // time counted before the last pause
  let since = $state<number | null>(null)

  function read(key: string) {
    try { return localStorage.getItem(key) || '' } catch { return '' }
  }

  const page = $derived(deck[i])
  const next = $derived(deck[i + 1])
  const spent = $derived(Math.floor((banked + (since === null ? 0 : Math.max(0, now - since))) / 1000))
  const two = (n: number) => String(n).padStart(2, '0')
  const timer = $derived(`${spent >= 3600 ? Math.floor(spent / 3600) + ':' : ''}${two(Math.floor(spent / 60) % 60)}:${two(spent % 60)}`)

  let talk: BroadcastChannel | undefined
  const send = (key: string) => talk?.postMessage({ t: 'key', key })

  function pause() {
    now = Date.now()
    if (since === null) since = now
    else { banked += now - since; since = null }
  }
  function reset() {
    banked = 0
    now = Date.now()
    if (since !== null) since = now
  }
  function resize(by: number) {
    size = Math.max(14, Math.min(size + by, 48))
    try { localStorage.setItem('orbis-notes-size', String(size)) } catch {}
  }

  onMount(() => {
    const app = read('orbis-theme')
    if (app) document.documentElement.dataset.theme = app
    document.documentElement.dataset.look = read('orbis-look')
    since = Date.now()
    talk = new BroadcastChannel('orbis-talk')
    talk.onmessage = ({ data }) => {
      if (data.t === 'deck') { deck = data.pages; theme = data.theme; title = data.title }
      else if (data.t === 'state') { i = data.i; shown = data.shown; black = data.black }
      else if (data.t === 'end') window.close()
    }
    talk.postMessage({ t: 'hello' })
    const tickTock = setInterval(() => (now = Date.now()), 500)
    const keys = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey || e.key === 'Tab' || e.key === 'Shift') return
      if ((e.target as HTMLElement).closest('button') && (e.key === ' ' || e.key === 'Enter')) return
      if (e.key === '+' || e.key === '=') resize(2)
      else if (e.key === '-') resize(-2)
      else if (e.key.toLowerCase() !== 's') send(e.key)
      e.preventDefault()
    }
    window.addEventListener('keydown', keys)
    return () => { talk?.close(); clearInterval(tickTock); window.removeEventListener('keydown', keys) }
  })
</script>

<main aria-label="Presenter view">
  <header>
    <h1>{title || 'Waiting for the slides…'}</h1>
    <span class="timer" role="timer" aria-label="Time spent">{timer}</span>
    <button onclick={pause}>{since === null ? 'Resume' : 'Pause'}</button>
    <button onclick={reset}>Reset</button>
    <time>{new Date(now).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })}</time>
  </header>
  <section class="current" aria-label="Current slide">
    {#if page}<SlideView {page} {theme} steps={shown} />{/if}
    <nav>
      <button onclick={() => send('ArrowLeft')}>← Back</button>
      <span class="count">{deck.length ? i + 1 : 0} / {deck.length}</span>
      <button class="primary" onclick={() => send('ArrowRight')}>Next →</button>
      <button aria-pressed={black} onclick={() => send('b')}>Black</button>
    </nav>
  </section>
  <aside aria-label="Next slide">
    <h2>Next</h2>
    {#if next}<SlideView page={next} {theme} />{:else}<p class="muted">The end.</p>{/if}
  </aside>
  <section class="notes" aria-label="Speaker notes">
    <header>
      <h2>Notes</h2>
      <button aria-label="Smaller text" onclick={() => resize(-2)}>A−</button>
      <button aria-label="Larger text" onclick={() => resize(2)}>A+</button>
    </header>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="text" style="font-size: {size}px" onclick={(e) => { if ((e.target as Element).closest('a')) e.preventDefault() }}>
      {#if page?.notes}{@html page.notes}{:else}<p class="muted">No notes on this slide.</p>{/if}
    </div>
  </section>
</main>

<style>
  main { display: grid; grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); grid-template-rows: auto auto minmax(0, 1fr); gap: 12px 16px; height: 100vh; padding: 12px 16px; background: var(--sheet); }
  /* In a short window (a small screen at 200%) the slides give way, so there is room to read the notes. */
  main :global(.mini) { max-width: calc(max(120px, 100vh - 340px) * 16 / 9); }
  main > header { grid-column: 1 / -1; display: flex; align-items: center; gap: 8px; }
  h1 { flex: 1; min-width: 0; margin: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; font-size: 20px; }
  h2 { flex: 1; margin: 0 0 4px; font-size: 16px; color: var(--ink-2); }
  .timer { font-size: 28px; font-weight: 700; font-variant-numeric: tabular-nums; }
  time { font-size: 20px; color: var(--ink-2); font-variant-numeric: tabular-nums; }
  nav { display: flex; align-items: center; gap: 8px; margin-top: 8px; }
  .count { font-variant-numeric: tabular-nums; }
  .notes { grid-column: 1 / -1; display: flex; flex-direction: column; min-height: 0; border-top: 1px solid var(--line); padding-top: 8px; }
  .notes header { display: flex; align-items: center; }
  .text { flex: 1; min-height: 0; overflow: auto; user-select: text; line-height: 1.5; }
</style>
