<script lang="ts">
  // The quick-capture box: its own window, which may only add to today's note and close itself.
  import { captureAppend, captureClose } from './api'

  let text = $state('')
  let error = $state('')
  let busy = false

  async function keys(e: KeyboardEvent) {
    if (e.isComposing) return
    if (e.key === 'Escape') { e.preventDefault(); captureClose() }
    else if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault()
      if (busy) return
      busy = true
      try { await captureAppend(text); text = ''; error = '' } // the window closes itself
      catch (err) { error = String(err) }
      busy = false
    }
  }
</script>

<main>
  <!-- svelte-ignore a11y_autofocus -->
  <textarea autofocus aria-label="Add to today’s note" placeholder="Add to today’s note" bind:value={text} onkeydown={keys} onfocus={() => (error = '')}></textarea>
  <p role={error ? 'alert' : undefined} class:error={!!error}>{error || 'Enter saves, Shift+Enter starts a new line, Esc closes'}</p>
</main>

<style>
  main { display: flex; flex-direction: column; gap: 6px; height: 100vh; padding: 10px; background: var(--sheet); color: var(--ink); }
  textarea { flex: 1; min-height: 0; resize: none; padding: 8px 10px; border: 1.5px solid var(--line); border-radius: 10px; background: var(--sheet); color: var(--ink); font: 16px/1.45 var(--read); }
  textarea:focus-visible { outline: 2px solid var(--agent); outline-offset: -2px; }
  p { margin: 0; font-size: 13px; color: var(--ink-2); }
  .error { color: var(--danger); }
</style>
