<!-- Piece 3: the New agent menu in the terminal's bar. -->
<script lang="ts">
  import { AGENTS, agents, get, look, start } from './agents.svelte'
  import Icon from './Icon.svelte'
  import { menu } from './menu'

  let open = $state(false)
  let place = $state('')
  let button = $state<HTMLButtonElement>()

  // Above the button, as the terminal is at the bottom; below it when a tall terminal leaves no room.
  function show(node: HTMLElement) {
    const r = button!.getBoundingClientRect(), above = r.top - node.offsetHeight - 6
    node.style.bottom = 'auto'
    node.style.top = `${above >= 8 ? above : Math.max(8, Math.min(r.bottom + 6, innerHeight - node.offsetHeight - 8))}px`
    return menu(node, () => (open = false)).destroy
  }

  async function toggle() {
    if (open) { open = false; return }
    await look()
    // Never off the window.
    const r = button!.getBoundingClientRect()
    place = `left:${Math.max(8, Math.min(r.left, innerWidth - 308))}px; bottom:${innerHeight - r.top + 6}px`
    open = true
  }
</script>

<button class="open" bind:this={button} aria-label="New agent" title="New agent" aria-haspopup="menu" aria-expanded={open} onclick={toggle}><Icon name="agent" /></button>
{#if open && agents.found}
  <div class="pop menu" style={place} role="menu" aria-label="New agent" aria-describedby="agents-about{agents.found.length ? '' : ' agents-none'}" {@attach show}>
    <p id="agents-about">Coding agents are AI programs that can read and change files here. What they read is sent to the company that makes them. Files they edit directly aren’t marked for undo. To see each change before it is written, use Ask Claude instead.</p>
    {#if !agents.found.length}<p id="agents-none">No coding agent is installed on this computer.</p>{/if}
    {#each AGENTS as a (a.program)}
      <button role="menuitem" onclick={() => { open = false; if (agents.found?.includes(a.program)) start(a); else { button?.focus(); get(a) } }}>
        {a.name}
        {#if !agents.found.includes(a.program)}<small>Not installed. Get it, then restart Orbis</small>{:else if a.alone}<small>Not linked to Orbis: its changes aren't marked for undo</small>{/if}
      </button>
    {/each}
  </div>
{/if}

<style>
  .open { display: flex; flex: none; padding: 6px; }
  .pop { position: fixed; z-index: 5; width: 300px; border-radius: 12px; background: var(--sheet-2); box-shadow: 0 10px 34px #17122b55; }
  .menu { display: grid; padding: 6px; color: var(--ink); }
  .menu button { display: grid; text-align: left; }
  .menu button:hover, .menu button:focus { background: var(--mark); }
  .menu p { margin: 0; padding: 6px 11px 8px; }
  small { color: var(--ink-2); font-size: 13px; }
  .menu button:is(:hover, :focus) small { color: var(--ink); }
</style>
