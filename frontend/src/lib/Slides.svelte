<script lang="ts">
  import { onMount, tick } from 'svelte'
  import * as api from './api'
  import { slides, fixRefs, enhance } from './md'

  let { doc, onclose }: { doc: api.Doc; onclose: () => void } = $props()

  const isHTML = $derived(/\.html?$/i.test(doc.card.path))
  const deck = $derived(isHTML ? [] : slides(doc.content))
  let i = $state(0)
  let exit: HTMLButtonElement
  let stage = $state<HTMLDivElement>()
  let slideEl = $state<HTMLDivElement>()

  // A slide taller than the screen shrinks a little first, and scrolls past that.
  function fit() {
    if (!stage || !slideEl) return
    slideEl.style.zoom = '1'
    for (let z = 0.95; z >= 0.7 && stage.scrollHeight > stage.clientHeight + 1; z -= 0.05) slideEl.style.zoom = String(z)
  }
  $effect(() => {
    void i; void deck
    if (!slideEl) return
    fixRefs(slideEl, doc.card.path)
    for (const img of slideEl.querySelectorAll('img')) img.onload = fit
    enhance(slideEl).then(fit)
    tick().then(() => { fit(); if (stage) stage.scrollTop = 0 })
  })

  const step = (by: number) => (i = Math.max(0, Math.min(i + by, deck.length - 1)))
  // Down, Page Down and Space read the rest of a tall slide before moving on.
  function scroll(dir: 1 | -1) {
    if (!stage) return false
    const room = dir > 0 ? stage.scrollHeight - stage.clientHeight - stage.scrollTop : stage.scrollTop
    if (room < 2) return false
    stage.scrollBy({ top: dir * stage.clientHeight * 0.8 })
    return true
  }

  onMount(() => {
    api.setFullscreen(true).catch(() => {})
    exit.focus() // keys start here, not in the page's frame
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onclose()
      else if (e.key === 'ArrowRight') { e.preventDefault(); step(1) }
      else if (e.key === 'ArrowLeft') { e.preventDefault(); step(-1) }
      else if (['ArrowDown', 'PageDown', ' '].includes(e.key)) { e.preventDefault(); if (!scroll(1)) step(1) }
      else if (['ArrowUp', 'PageUp'].includes(e.key)) { e.preventDefault(); if (!scroll(-1)) step(-1) }
      else if (e.key === 'Home') i = 0
      else if (e.key === 'End') i = deck.length - 1
    }
    window.addEventListener('keydown', key)
    window.addEventListener('resize', fit)
    return () => { window.removeEventListener('keydown', key); window.removeEventListener('resize', fit); api.setFullscreen(false).catch(() => {}) }
  })

  function click(e: MouseEvent) {
    if ((e.target as HTMLElement).closest('a, button, summary, input')) e.preventDefault() // nothing navigates away mid-talk
    else step(1)
  }
</script>

<div class="deck" role="dialog" aria-modal="true" aria-label="Presentation">
  {#if isHTML}
    <iframe title={doc.card.title} src={api.vaultURL(doc.card.path)} sandbox="allow-scripts allow-popups allow-forms allow-modals"></iframe>
  {:else}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="stage" bind:this={stage} onclick={click}>
      <div class="slide prose" bind:this={slideEl} aria-live="polite">{@html deck[i] ?? ''}</div>
    </div>
    <div class="progress" style="width: {deck.length ? ((i + 1) / deck.length) * 100 : 0}%"></div>
    <span class="count">{deck.length ? i + 1 : 0} / {deck.length}</span>
  {/if}
  <button class={['close', { over: isHTML }]} bind:this={exit} onclick={onclose}>Exit <kbd>Esc</kbd></button>
</div>

<style>
  .deck { position: fixed; inset: 0; z-index: 10; background: var(--sheet); color: var(--ink); }
  iframe { position: absolute; inset: 0; width: 100%; height: 100%; border: 0; background: #fff; }
  .stage { position: absolute; inset: 0; display: flex; overflow-y: auto; }
  /* margin:auto centres without ever cutting off the top of a tall slide */
  .slide { margin: auto; width: 100%; max-width: 30em; padding: 9vh 6vw; font-size: clamp(20px, min(2.7vw, 4.6vh), 44px); line-height: 1.5; }
  .slide :global(h1) { font-size: 2.3em; margin: 0 0 .4em; }
  .slide :global(h2) { font-size: 1.9em; margin: 0 0 .5em; }
  .slide :global(h3) { font-size: 1.35em; }
  .slide :global(table) { font-size: .85em; }
  .slide :global(img) { max-height: 60vh; }
  .slide :global(.copy) { display: none; }
  .slide :global(input) { pointer-events: none; }
  .progress { position: absolute; left: 0; bottom: 0; height: 5px; background: var(--agent); transition: width .2s; }
  .count { position: absolute; right: 24px; bottom: 16px; color: var(--ink-2); font-size: 16px; font-variant-numeric: tabular-nums; }
  .close { position: absolute; top: 12px; right: 16px; color: var(--ink-2); background: var(--sheet-2); }
  .close.over { background: var(--sheet); border: 1.5px solid var(--line); color: var(--ink); } /* stays visible over any page */
</style>
