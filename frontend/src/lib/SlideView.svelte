<script lang="ts">
  import { tick } from 'svelte'
  import { enhance, fixRefs } from './md'
  import { fit, type Page } from './present'

  // A slide drawn small: `from` is its note's path, or empty when images are already inside.
  let { page, theme, from = '', steps = Infinity }: { page: Page; theme: string; from?: string; steps?: number } = $props()
  let width = $state(0)
  let frame = $state<HTMLDivElement>()
  let slide = $state<HTMLDivElement>()

  $effect(() => {
    void page.html; void steps
    if (!slide || !frame) return
    if (from) fixRefs(slide, from)
    // Without `from` the maths is already drawn, but this window still needs its styles.
    else if (slide.querySelector('.katex')) import('katex/dist/katex.min.css')
    slide.querySelectorAll('.step').forEach((e, k) => e.classList.toggle('pending', k >= steps))
    const again = () => fit(frame!, slide!)
    for (const img of slide.querySelectorAll('img')) img.onload = again
    if (from) enhance(slide).then(again)
    tick().then(again)
  })
</script>

<div class="mini" bind:clientWidth={width} inert>
  <div class="slide-frame" data-deck={theme || undefined} bind:this={frame} style="transform: scale({width / 1280})">
    <div class="slide prose layout-{page.layout}" bind:this={slide}>{@html page.html}</div>
  </div>
</div>

<style>
  .mini { width: 100%; aspect-ratio: 16 / 9; overflow: hidden; position: relative; border-radius: 8px; border: 1px solid var(--line); }
  .slide-frame { position: absolute; top: 0; left: 0; transform-origin: top left; }
</style>
