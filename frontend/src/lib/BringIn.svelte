<!-- "Bring notes in": open an Obsidian vault as it is, or copy a Notion export or a folder
     of Markdown into a new folder, after showing what would happen. -->
<script lang="ts">
  import * as api from './api'
  import Icon from './Icon.svelte'

  let { onfolder, ondone }: { onfolder: () => void; ondone: () => Promise<unknown> } = $props()

  let dialog = $state<HTMLDialogElement>()
  let found = $state.raw<api.Brought | null>(null)
  let done = $state(false)
  let busy = $state('')
  let error = $state('')

  export function show() {
    if (!busy) { found = null; done = false; error = '' }
    dialog?.showModal()
  }

  async function run(doing: string, work: () => Promise<void>) {
    busy = doing
    error = ''
    try { await work() } catch (e) { error = String(e) }
    busy = ''
  }
  const pick = (kind: 'notion' | 'folder') => run('Looking through it…', async () => { found = await api.bringPreview(kind) })
  const start = () => run('Copying…', async () => {
    found = await api.bringImport()
    done = true
    await ondone()
  })

  const count = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`
  const counts = $derived(found && [count(found.pages, 'page'), found.databases ? count(found.databases, 'database') : '', count(found.files, 'other file')].filter(Boolean).join(', '))
</script>

<dialog class="bring" bind:this={dialog} aria-labelledby="bring-title">
  <header>
    <h2 id="bring-title">Bring notes in</h2>
    <button aria-label="Close" onclick={() => dialog?.close()}><Icon name="close" /></button>
  </header>

  {#if busy}
    <p role="status">{busy}</p>
  {:else if !found}
    <button class="way" onclick={() => { dialog?.close(); onfolder() }}>
      <b>Open an Obsidian vault</b>
      <span>Pick the vault folder and work in it directly. Nothing is copied or converted, and Obsidian can still open it.</span>
    </button>
    <button class="way" onclick={() => pick('notion')}>
      <b>Import from Notion</b>
      <span>In Notion, export as “Markdown &amp; CSV” or “HTML”, then pick the zip here. It is copied into a new folder.</span>
    </button>
    <button class="way" onclick={() => pick('folder')}>
      <b>Import a folder of Markdown</b>
      <span>Copies the folder into a new one here. The original stays where it is.</span>
    </button>
  {:else}
    <p role="status">{done ? 'Imported' : 'Found'} {counts}{done ? ' into ' : '. It will go into a new folder, '}<b>{found.folder}</b>. {done ? '' : 'Nothing you have is changed.'}</p>
    {#if found.skipped.length}
      <p>{done ? 'Left out' : 'Will be left out'}: {found.skipped.length}</p>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <ul tabindex="0" aria-label="Left out">
        {#each found.skipped.slice(0, 100) as s, i (i)}<li><span>{s.name}</span> {s.reason}</li>{/each}
        {#if found.skipped.length > 100}<li>and {found.skipped.length - 100} more</li>{/if}
      </ul>
    {/if}
    <div class="actions">
      {#if done}
        <button class="primary" onclick={() => dialog?.close()}>Done</button>
      {:else}
        <button class="primary" onclick={start}>Import</button>
        <button onclick={() => (found = null)}>Back</button>
      {/if}
    </div>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</dialog>

<style>
  .bring { width: min(560px, calc(100vw - 32px)); max-height: calc(100vh - 32px); overflow-y: auto; padding: 18px 22px 20px; border: 0; border-radius: 14px; background: var(--sheet); color: var(--ink); box-shadow: 0 18px 60px #17122b66; }
  .bring::backdrop { background: #17122b66; }
  header { display: flex; align-items: center; }
  h2 { flex: 1; margin: 0; font-size: 26px; font-weight: 800; }
  header button { display: flex; padding: 6px; }
  p { margin: 10px 0; color: var(--ink-2); }
  p b { color: var(--ink); }
  .way { display: block; width: 100%; margin-top: 8px; padding: 12px 16px; border-radius: 12px; background: var(--sheet-2); text-align: left; }
  .way:hover { box-shadow: inset 0 0 0 2px var(--agent); }
  .way b { display: block; font-size: 17px; }
  .way span { display: block; color: var(--ink-2); font-weight: 500; font-size: 14.5px; }
  ul { max-height: 160px; overflow: auto; margin: 0 0 10px; padding: 8px 12px; border-radius: 10px; background: var(--sheet-2); list-style: none; font-size: 14.5px; color: var(--ink-2); overflow-wrap: anywhere; }
  li span { font-family: var(--mono); font-size: 13px; color: var(--ink); }
  .actions { display: flex; gap: 6px; }
  .actions button { padding: 8px 18px; }
  .error { color: var(--danger); }
</style>
