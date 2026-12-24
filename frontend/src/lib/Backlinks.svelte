<script lang="ts">
  import * as api from './api'

  let { doc, onopen }: { doc: api.Doc; onopen: (p: string) => void } = $props()
  let found = $state<{ linked: api.Reference[]; mentions: api.Reference[] }>({ linked: [], mentions: [] })

  $effect(() => {
    void doc.revision
    const path = doc.card.path
    api.references(path)
      .then((r) => { if (path === doc.card.path) found = r })
      .catch(() => (found = { linked: [], mentions: [] }))
  })
  const name = (p: string) => p.slice(p.lastIndexOf('/') + 1).replace(/\.(md|markdown)$/i, '')
</script>

{#snippet list(title: string, items: api.Reference[])}
  <h4>{title}</h4>
  <ul>
    {#each items as r (r.path)}
      <li><button onclick={() => onopen(r.path)} title={r.path}><b>{name(r.path)}</b>{#if r.line}<small>{r.line}</small>{/if}</button></li>
    {/each}
  </ul>
{/snippet}

{#if found.linked.length}{@render list('Linked here', found.linked)}{/if}
{#if found.mentions.length}{@render list('Mentions without a link', found.mentions)}{/if}

<style>
  h4 { font-size: 15px; font-weight: 700; margin: 20px 0 6px; }
  ul { list-style: none; margin: 0; padding: 0; }
  button { display: block; width: calc(100% + 12px); margin: 0 -6px; padding: 3px 6px; text-align: left; font-weight: 500; }
  b { font-weight: 600; }
  small { display: block; color: var(--ink-2); font-size: 13.5px; overflow-wrap: anywhere; line-height: 1.3; }
</style>
