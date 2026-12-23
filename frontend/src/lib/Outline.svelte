<!-- The headings of a long note; click one to jump there. -->
<script lang="ts">
  import type { Heading } from './md'

  let { items, onjump }: { items: Heading[]; onjump: (h: Heading) => void } = $props()
  let open = $state(false)
  const top = $derived(Math.min(...items.map((h) => h.level)))
</script>

{#if items.length > 2}
  <details class="outline" bind:open>
    <summary>Outline</summary>
    <ul>
      {#each items as h (h.id)}
        <li style="padding-left: {(h.level - top) * 14}px"><button type="button" onclick={() => { open = false; onjump(h) }}>{h.text || 'Untitled'}</button></li>
      {/each}
    </ul>
  </details>
{/if}

<style>
  .outline { position: absolute; top: 6px; right: 14px; z-index: 3; font: 600 14px/1.4 var(--ui); color: var(--ink-2); text-align: right; }
  summary { display: inline-block; list-style: none; cursor: pointer; padding: 2px 10px; border-radius: 7px; background: var(--sheet); border: 1px solid var(--line); }
  summary::-webkit-details-marker { display: none; }
  ul { margin: 4px 0 0; padding: 6px; list-style: none; text-align: left; width: max-content; max-width: min(320px, 70vw); max-height: min(60vh, 420px); overflow: auto; background: var(--sheet); border: 1px solid var(--line); border-radius: 10px; box-shadow: 0 8px 24px rgb(0 0 0 / .18); }
  li button { display: block; width: 100%; text-align: left; padding: 3px 8px; border-radius: 6px; }
</style>
