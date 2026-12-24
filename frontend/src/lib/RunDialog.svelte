<!-- Why something can't be run, or the form that changes what a kind of file is run with. -->
<script lang="ts">
  import { onMount, untrack } from 'svelte'

  let { title, message = '', command, custom = false, change, save, onclose }: {
    title: string; message?: string
    /** Given: the form, starting from this command. */
    command?: string; custom?: boolean
    change?: () => void
    save?: (command: string) => Promise<unknown>
    onclose: () => void
  } = $props()

  let dialog: HTMLDialogElement
  let typed = $state(untrack(() => command ?? ''))
  let error = $state('')
  onMount(() => dialog.showModal())

  async function store(value: string) {
    try { await save!(value.trim()); dialog.close() } catch (e) { error = String(e) }
  }
</script>

<dialog class="run-dialog" bind:this={dialog} aria-labelledby="run-title" {onclose}>
  <h2 id="run-title">{title}</h2>
  {#if command === undefined}
    <p>{message}</p>
    <footer>
      {#if change}<button class="other" onclick={() => { dialog.close(); change() }}>Change command…</button>{/if}
      <!-- svelte-ignore a11y_autofocus -->
      <button class="primary" autofocus onclick={() => dialog.close()}>Close</button>
    </footer>
  {:else}
    <form onsubmit={(e) => { e.preventDefault(); store(typed) }}>
      <!-- svelte-ignore a11y_autofocus -->
      <input autofocus bind:value={typed} aria-label="Command" spellcheck="false" autocomplete="off" />
      <p>Write {'{file}'} where the file's name goes. Use one program and its options; | and &amp;&amp; don't work. This applies to this folder, on this computer.</p>
      {#if error}<p class="bad" role="alert">{error}</p>{/if}
      <footer>
        {#if custom}<button type="button" class="other" onclick={() => store('')}>Use the usual one</button>{/if}
        <button type="button" class="other" onclick={() => dialog.close()}>Cancel</button>
        <button class="primary">Save</button>
      </footer>
    </form>
  {/if}
</dialog>

<style>
  dialog { width: min(520px, calc(100vw - 32px)); padding: 20px 24px; border: 0; border-radius: 14px; background: var(--sheet); color: var(--ink); box-shadow: 0 18px 60px #17122b66; }
  dialog::backdrop { background: #17122b66; }
  h2 { margin: 0 0 8px; font-size: 22px; font-weight: 700; overflow-wrap: anywhere; }
  p { margin: 8px 0; color: var(--ink-2); overflow-wrap: anywhere; }
  input { font-family: var(--mono); font-size: 14px; }
  .bad { color: var(--danger); }
  footer { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; margin-top: 16px; }
  .other { border: 1px solid var(--line); }
</style>
