<script lang="ts">
  // The project's own scripts and a preview of what they serve. Self-contained: it fills its
  // parent, which has to be positioned, so it can sit on either side of a split.
  import { onMount, tick } from 'svelte'
  import * as api from './api'
  import Icon from './Icon.svelte'
  import Preview from './Preview.svelte'
  import { run } from './jobs'
  import { localAddress, previewing, printed, running, shown, type Script } from './project'
  import './panes.css'

  let { onerror }: { onerror: (e: unknown) => void } = $props()
  let scripts = $state.raw<Script[] | null>(null)
  let more = $state(false)
  let installed = $state.raw<string[]>([])
  let typed = $state('')
  let refused = $state(false)
  let failed = $state(false)
  let box = $state<HTMLInputElement>()

  /** By folder and tool, in the order given. */
  const groups = $derived.by(() => {
    const by = new Map<string, Script[]>()
    for (const s of scripts ?? []) {
      const at = `${s.folder}\n${s.tool}`
      by.set(at, [...(by.get(at) ?? []), s])
    }
    return [...by].map(([at, list]) => ({ at, list, folder: list[0].folder, tool: list[0].tool }))
  })

  const MANIFEST = /(^|\/)(package\.json|package-lock\.json|pnpm-lock\.yaml|yarn\.lock|bun\.lockb?|Cargo\.toml|(GNUm|M|m)akefile|go\.mod|main\.go)$/
  async function load() {
    try {
      const found = await api.call<{ scripts: Script[]; more: boolean }>('project_scripts')
      const list = found.scripts
      more = found.more
      installed = await api.programs([...new Set(list.map((s) => s.tool))])
      scripts = list
      failed = false
    } catch (e) { failed = true; onerror(e) }
  }
  onMount(() => {
    load()
    return api.onVaultChanged((paths) => { if (!paths.length || paths.some((p) => MANIFEST.test(p))) load() })
  })

  // Only ever from a click: see jobs.ts, which also asks about trust and shows what went wrong.
  const slot = (s: Script) => `script ${s.folder} ${s.tool} ${s.name}`
  const isOn = (s: Script) => $running.includes(slot(s))
  async function start(s: Script) {
    const at = slot(s), job = { words: s.words, title: `${s.tool} ${s.name}${s.folder ? ` (${shown(s.folder)})` : ''}`, slot: at }
    if ($running.includes(at)) return run(job) // which shows its tab and says it is still running
    running.update((all) => [...all, at])
    await run(job) // settles when it has ended, or never ran
    running.update((all) => all.filter((a) => a !== at))
  }

  // The button that had focus goes away with the preview.
  async function back() {
    previewing.set('')
    await tick()
    box?.focus()
  }

  function go(e: SubmitEvent) {
    e.preventDefault()
    const address = localAddress(typed)
    refused = !address
    if (address) previewing.set(address)
  }
</script>

{#if $previewing}
  <Preview address={$previewing} onback={back} onexternal={(u) => api.openExternal(u).catch(onerror)} />
{:else}
  <div class="pane project">
    <form class="controls" onsubmit={go}>
      <input aria-label="Local address" placeholder="Running site, e.g. localhost:3000" bind:this={box} bind:value={typed} oninput={() => (refused = false)} />
      <button type="submit">Preview</button>
    </form>
    {#if refused}<p class="status bad" role="alert">Type an address on this computer, with its port, like localhost:3000.</p>{/if}
    <!-- Always here, so an address that turns up is read out. -->
    <div role="status">
      {#each $printed as address (address)}
        <p class="status offer"><button class="do" onclick={() => previewing.set(address)}>Preview {address}</button> printed in the terminal</p>
      {/each}
    </div>

    {#if failed}
      <p class="status bad">Couldn’t read this folder’s scripts.</p>
    {:else if !scripts}
      <p class="status">Looking for scripts…</p>
    {:else if !scripts.length}
      <p class="status">No scripts here. Orbis looks for package.json, Cargo.toml, a Makefile and go.mod, in this folder and one folder down. To preview a site that’s already running, type its address above.</p>
    {/if}
    {#if more}<p class="status">Not everything is listed: Orbis reads 100 folders and 500 scripts at most.</p>{/if}
    {#each groups as { at, folder, tool, list } (at)}
      <h3>{shown(folder) || 'This folder'} <small>{tool}</small></h3>
      {#if !installed.includes(tool)}<p class="status bad">{tool} isn’t installed on this computer. Install it, then restart Orbis.</p>{/if}
      <ul>
        {#each list as s (s.name)}
          <li>
            <button class="go" disabled={!installed.includes(tool)} title={[s.words.join(' '), s.says].filter(Boolean).map(shown).join('\n')} onclick={() => start(s)}
              aria-label={`Run ${s.name}${s.says ? `: ${shown(s.says)}` : ''}${isOn(s) ? ' (running)' : ''}`}>
              <Icon name="run" /><span class="name">{s.name}</span><span class="says">{shown(s.says)}</span>{#if isOn(s)}<span class="on">Running</span>{/if}
            </button>
          </li>
        {/each}
      </ul>
    {/each}
  </div>
{/if}

<style>
  /* Two classes, to win over the shared rows. */
  .project .go { display: flex; align-items: center; gap: 8px; white-space: nowrap; }
  .project .go :global(svg) { flex: none; width: 14px; height: 14px; }
  .name { flex: none; max-width: 60%; overflow: hidden; text-overflow: ellipsis; font-weight: 600; }
  .says { min-width: 0; overflow: hidden; text-overflow: ellipsis; font: 13px var(--mono); color: var(--ink-2); }
  .on { flex: none; margin-left: auto; font-size: 13px; color: var(--ink-2); }
  .offer { display: flex; flex-wrap: wrap; align-items: baseline; gap: 8px; }
  .offer button { overflow-wrap: anywhere; text-align: left; }
</style>
