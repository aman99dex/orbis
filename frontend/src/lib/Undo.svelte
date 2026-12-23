<script lang="ts">
  import * as api from './api'

  // What a rewrite across files did, and the way back.
  let { done = $bindable(), what, onchange }: { done: api.Outcome | null; what: string; onchange: () => void } = $props()
  let undone = $state<api.Outcome | null>(null)
  let error = $state('')
  $effect(() => { if (done) undone = null })

  async function undo() {
    if (!done) return
    try { undone = await api.undoRewrite(done.changed); done = null; onchange() } catch (e) { error = String(e) }
  }
  const files = (n: number) => `${n} ${n === 1 ? 'note' : 'notes'}`
  const skips = (o: api.Outcome) => o.skipped.map((s) => `${s.path} (${s.reason})`).join(', ')
</script>

<div role="status">
  {#if done}
    <p class="status">Changed {done.count} {done.count === 1 ? 'place' : 'places'} in {files(done.changed.length)}.
      {#if done.changed.length}<button class="do" onclick={undo}>Undo this {what}</button>{/if}</p>
    {#if done.skipped.length}<p class="status bad">Left alone: {skips(done)}</p>{/if}
  {/if}
  {#if undone}
    <p class="status">Put back {files(undone.changed.length)}.</p>
    {#if undone.skipped.length}<p class="status bad">Not put back: {skips(undone)}</p>{/if}
  {/if}
  {#if error}<p class="status bad">{error}</p>{/if}
</div>
