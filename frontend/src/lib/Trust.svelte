<script lang="ts">
  import * as api from './api'
  import { typed } from './jobs'

  let { folder, root, onerror }: { folder: string; root: string; onerror: (e: unknown) => void } = $props()
  let dialog = $state<HTMLDialogElement>()
  let words = $state<string[]>([])
  let soon = $state(false)
  let waiting: ((yes: boolean) => void)[] = []

  /** True at once for a folder already trusted; otherwise asks, showing what is about to run. */
  export async function ask(run: string[] = []): Promise<boolean> {
    if (await api.trusted()) return true
    if (dialog?.open) return false // one answer is for the one command it shows
    words = run
    // A note decides where its Run button is: the second click of a double click must not land on yes.
    soon = true
    setTimeout(() => (soon = false), 700)
    dialog?.showModal()
    return new Promise((r) => waiting.push(r))
  }
  function answer(yes: boolean) {
    const all = waiting
    waiting = []
    dialog?.close()
    for (const r of all) r(yes)
  }
  async function yes() {
    try { await api.trustFolder(root); answer(true) } catch (e) { onerror(e); answer(false) }
  }
</script>

<dialog bind:this={dialog} aria-labelledby="trust-title" aria-describedby="trust-why" onclose={() => answer(false)}>
  <h2 id="trust-title">Do you trust the files in “{folder}”?</h2>
  <p class="where">{root}</p>
  <div id="trust-why">
    {#if words.length}<p>About to run: <code>{typed(words)}</code></p>{/if}
    <p>Programs started here can do anything you can do on this computer, and files in the folder can change what they do.</p>
    <p>Say yes for your own folders. Say no if someone else sent you this one and you haven’t looked through it. If you say yes, you won’t be asked again for this folder.</p>
  </div>
  <footer>
    <!-- svelte-ignore a11y_autofocus -->
    <button class="other" autofocus onclick={() => answer(false)}>No, don’t run anything</button>
    <button class="other" disabled={soon} onclick={yes}>Yes, I trust it</button>
  </footer>
</dialog>

<style>
  dialog { width: min(520px, calc(100vw - 32px)); padding: 20px 24px; border: 0; border-radius: 14px; background: var(--sheet); color: var(--ink); box-shadow: 0 18px 60px #17122b66; }
  dialog::backdrop { background: #17122b66; }
  h2 { margin: 0 0 8px; font-size: 24px; font-weight: 800; overflow-wrap: anywhere; }
  p { margin: 8px 0; color: var(--ink-2); }
  .where { margin-top: -4px; color: var(--ink-3); overflow-wrap: anywhere; }
  code { display: block; max-height: 6em; overflow: auto; margin-top: 4px; padding: 6px 10px; border-radius: 8px; background: var(--sheet-2); color: var(--ink); font: 13px/1.5 var(--mono); overflow-wrap: anywhere; }
  footer { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; margin-top: 16px; }
  .other { border: 1px solid var(--line); }
</style>
