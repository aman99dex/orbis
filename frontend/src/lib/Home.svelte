<script lang="ts">
  import type { AgentChange, Card } from './api'
  import Icon from './Icon.svelte'
  import { agentName } from './changes'

  let { cards, changes, onopen, onnew, onfolder, onconnect, onimport, onbring }: {
    cards: Card[]; changes: AgentChange[]
    onopen: (p: string, newTab?: boolean) => void
    onnew: () => void; onfolder: () => void; onconnect: () => void; onimport: () => void; onbring: () => void
  } = $props()

  // "2 min ago", "Yesterday", "Monday", as on the mockup's home screen.
  function ago(iso: string): string {
    const d = new Date(iso), s = (Date.now() - d.getTime()) / 1000
    if (s < 60) return 'just now'
    if (s < 3600) return `${Math.floor(s / 60)} min ago`
    const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(d).setHours(0, 0, 0, 0)) / 864e5)
    if (days < 1) return s < 7200 ? '1 hour ago' : `${Math.floor(s / 3600)} hours ago`
    if (days === 1) return 'Yesterday'
    if (days < 7) return d.toLocaleDateString(undefined, { weekday: 'long' })
    return d.toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: days > 300 ? 'numeric' : undefined })
  }

  const byPath = $derived(new Map(cards.map((c) => [c.path, c])))
  const changed = $derived(changes.filter((c) => byPath.has(c.path)))
  const recent = $derived([...cards].sort((a, b) => b.updated.localeCompare(a.updated)).slice(0, 8))
  const open = (e: MouseEvent, p: string) => onopen(p, e.ctrlKey || e.metaKey || e.button === 1)
</script>

<div class="homepage">
  <div class="in">
    {#if cards.length}
      <h1>Pick up where you left off</h1>
    {:else}
      <h1>This folder is empty</h1>
      <p class="lead">Write a note, add files you already have, or connect an agent and let it fill the folder.</p>
    {/if}
    <div class="starts">
      <button onclick={onnew}>New note<small>Start writing straight away</small></button>
      <button onclick={onfolder}>Open a folder<small>Obsidian vaults work too</small></button>
      <button onclick={onconnect}>Connect an agent<small>Claude, Cursor or Codex</small></button>
    </div>
    {#if !cards.length}
      <button class="add" onclick={onimport}><Icon name="upload" />Add files from this computer</button>
      <button class="add" onclick={onbring}><Icon name="folder" />Bring notes in from Obsidian or Notion</button>
    {/if}

    {#if changed.length}
      <h2>Changed by agents since you were last here</h2>
      {#each changed as ch (ch.path)}
        {@const c = byPath.get(ch.path)!}
        <button class="item change" onclick={(e) => open(e, ch.path)} onauxclick={(e) => e.button === 1 && open(e, ch.path)}>
          <Icon name={(c.type as any) || 'file'} />
          <span><b>{c.title}</b><small>{c.summary || (ch.base === null ? 'New file' : 'Edited')}</small></span>
          <time datetime={ch.at}><span class="by">{agentName(ch.by)}</span>, {ago(ch.at)}</time>
        </button>
      {/each}
    {/if}

    {#if recent.length}
      <h2>Recent</h2>
      {#each recent as c (c.path)}
        <button class="item" onclick={(e) => open(e, c.path)} onauxclick={(e) => e.button === 1 && open(e, c.path)}>
          <Icon name={(c.type as any) || 'file'} />
          <span><b>{c.title}</b><small>{c.summary || c.path}</small></span>
          <time datetime={c.updated}>{ago(c.updated)}</time>
        </button>
      {/each}
    {/if}
  </div>
</div>

<style>
  .homepage { height: 100%; min-height: 0; overflow-y: auto; scrollbar-width: thin; scrollbar-color: var(--chrome-2) transparent; }
  .in { max-width: 860px; margin: 0 auto; padding: 44px 32px 60px; }
  h1 { font-size: 40px; font-weight: 800; line-height: 1.05; margin: 0 0 20px; }
  .lead { margin: -8px 0 20px; color: var(--ink-2); max-width: 60ch; }
  h2 { font-size: 20px; font-weight: 750; margin: 34px 0 8px; }
  .starts { display: grid; grid-template-columns: 1.5fr 1fr 1fr; gap: 10px; }
  .starts button { text-align: left; padding: 16px 18px; border-radius: 14px; background: var(--sheet-2); font-weight: 700; font-size: 17px; }
  .starts button:first-child { background: var(--btn); color: var(--btn-ink); }
  .starts small { display: block; color: inherit; white-space: normal; font-weight: 500; font-size: 14.5px; opacity: .82; margin-top: 2px; }
  .starts button:hover { box-shadow: inset 0 0 0 2px var(--agent); }
  .add { display: flex; align-items: center; gap: 8px; margin: 14px -10px 0; padding: 8px 10px; }
  .item { display: grid; grid-template-columns: 22px minmax(0, 1fr) auto; gap: 12px; align-items: center; width: calc(100% + 20px); padding: 10px; margin: 0 -10px; border-radius: 10px; text-align: left; font-size: 16px; font-weight: 500; }
  b { display: block; font-weight: 700; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  small { display: block; color: var(--ink-2); font-size: 14.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  time { color: var(--ink-3); font-size: 14.5px; }
  .item:hover time { color: var(--ink-2); }
  .by { color: var(--agent); font-weight: 600; }
  @media (max-width: 900px) { .starts { grid-template-columns: 1fr; } .in { padding: 24px 20px 40px; } h1 { font-size: 32px; } }
</style>
