<script lang="ts">
  // Files a search or a change left out: the first few by name, the rest on a click.
  let { what, names, count = names.length, bad = false }: { what: string; names: string[]; count?: number; bad?: boolean } = $props()
</script>

{#if names.length > 3}
  <details class="status" class:bad>
    <summary>{what}: {names.slice(0, 3).join(', ')} and {count - 3} more</summary>
    <ul>
      {#each names.slice(3, 100) as n}<li>{n}</li>{/each}
      {#if count > 100}<li>and {count - 100} more</li>{/if}
    </ul>
  </details>
{:else if names.length}
  <p class="status" class:bad>{what}: {names.join(', ')}</p>
{/if}

<style>
  summary { cursor: pointer; }
  ul { max-height: 240px; margin-top: 4px; padding-left: 18px; overflow-y: auto; }
</style>
