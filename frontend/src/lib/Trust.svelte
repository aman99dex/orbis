<script lang="ts">
  import * as api from './api'

  let { folder, onerror }: { folder: string; onerror: (e: unknown) => void } = $props()
  let dialog = $state<HTMLDialogElement>()
  let waiting: ((yes: boolean) => void)[] = []

  /** True at once for a folder already trusted; otherwise asks. */
  export async function ask(): Promise<boolean> {
    if (await api.trusted()) return true
    if (!dialog?.open) dialog?.showModal()
    return new Promise((r) => waiting.push(r))
  }
  function answer(yes: boolean) {
    const all = waiting
    waiting = []
    dialog?.close()
    for (const r of all) r(yes)
  }
  async function yes() {
    try { await api.trustFolder(); answer(true) } catch (e) { onerror(e); answer(false) }
  }
</script>

<dialog bind:this={dialog} aria-labelledby="trust-title" onclose={() => answer(false)}>
  <h2 id="trust-title">Do you trust the files in “{folder}”?</h2>
  <p>Programs started here can do anything you can do on this computer, and files in the folder can change what they do.</p>
  <p>Say yes for your own folders. Say no if someone else sent you this one and you haven’t looked through it. You are asked once per folder.</p>
  <footer>
    <!-- svelte-ignore a11y_autofocus -->
    <button class="other" autofocus onclick={() => answer(false)}>No, don’t run anything</button>
    <button class="primary" onclick={yes}>Yes, I trust it</button>
  </footer>
</dialog>

<style>
  dialog { width: min(520px, calc(100vw - 32px)); padding: 20px 24px; border: 0; border-radius: 14px; background: var(--sheet); color: var(--ink); box-shadow: 0 18px 60px #17122b66; }
  dialog::backdrop { background: #17122b66; }
  h2 { margin: 0 0 8px; font-size: 24px; font-weight: 800; overflow-wrap: anywhere; }
  p { margin: 8px 0; color: var(--ink-2); }
  footer { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; margin-top: 16px; }
  .other { border: 1px solid var(--line); }
</style>
