<!-- The divider between two sides: drag it, or focus it and use the arrow keys. -->
<script lang="ts">
  import { limit } from './split'

  let { share = $bindable() }: { share: number } = $props()
  let bar: HTMLDivElement

  const box = () => bar.parentElement!.getBoundingClientRect()
  const set = (to: number) => (share = limit(to, box().width))
  function drag(e: PointerEvent) {
    if (e.button !== 0) return
    e.preventDefault() // no text selection
    bar.focus({ preventScroll: true })
    bar.setPointerCapture(e.pointerId) // an HTML page beside it would swallow the moves
    const move = (m: PointerEvent) => { const b = box(); set((m.clientX - b.left) / b.width) }
    bar.addEventListener('pointermove', move)
    bar.addEventListener('lostpointercapture', () => bar.removeEventListener('pointermove', move), { once: true })
  }
  function keys(e: KeyboardEvent) {
    const by = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
    if (!by || e.altKey || e.ctrlKey || e.metaKey) return
    e.preventDefault()
    set(share + (by * 24) / box().width)
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div class="between" role="separator" aria-orientation="vertical" aria-label="Width of the two sides" aria-valuenow={Math.round(share * 100)} aria-valuemin="0" aria-valuemax="100"
  tabindex="0" bind:this={bar} onpointerdown={drag} onkeydown={keys}></div>

<style>
  /* One pixel wide in the layout, wider to the hand. */
  .between { position: relative; z-index: 6; flex: 0 0 1px; order: 1; background: var(--line); cursor: col-resize; touch-action: none; }
  .between::after { content: ''; position: absolute; inset: 0 -4px; }
  .between:hover::after, .between:focus-visible::after { background: var(--soft); }
  .between:focus { outline: none; }
</style>
