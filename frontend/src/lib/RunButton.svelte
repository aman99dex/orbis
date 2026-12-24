<script lang="ts">
  import type { Doc } from './api'
  import Icon from './Icon.svelte'
  import { menu } from './menu'
  import { changeCommand, runFile, runnable } from './run.svelte'
  import { endingOf } from './runPlan'

  // The Run button beside an open file's name. Shown only for files that can be run.
  let { doc }: { doc: Doc } = $props()
  let open = $state(false)
  let more = $state<HTMLButtonElement>()
</script>

{#if runnable(doc)}
  <div class="run">
    <button onclick={() => runFile(doc.card.path)} title="Run this file"><Icon name="run" />Run</button>
    <button class="more" bind:this={more} aria-label="Run options" title="Run options" aria-haspopup="menu" aria-expanded={open} onclick={() => (open = !open)}>▾</button>
    {#if open}
      <div class="menu" role="menu" aria-label="Run options" {@attach (node) => menu(node, () => (open = false)).destroy}>
        <button role="menuitem" onclick={() => { open = false; more!.focus(); changeCommand(endingOf(doc.card.path)) }}>Change command…</button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .run { position: relative; display: flex; flex: none; align-items: center; }
  .run > button { display: flex; align-items: center; gap: 6px; }
  .run > .more { padding-inline: 6px; }
  .menu { position: absolute; top: 100%; right: 0; z-index: 10; min-width: 190px; padding: 4px; background: var(--sheet); border: 1px solid var(--line); border-radius: 10px; box-shadow: 0 8px 24px rgb(0 0 0 / .18); color: var(--ink); }
  .menu button { display: block; width: 100%; text-align: left; white-space: nowrap; }
</style>
