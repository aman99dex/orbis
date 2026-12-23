<!-- What an agent changed in the open file. With `body` (Markdown) it renders the note
     with the changed blocks marked; without, it is just the bar with Keep and Undo. -->
<script lang="ts">
  import { onDestroy } from 'svelte'
  import * as api from './api'
  import { agentName, bodyOffset, diffLines, since, stripFrontmatter, type Hunk } from './changes'
  import { renderMarked, fixRefs } from './md'

  let { doc, body, onchange }: {
    doc: api.Doc; body?: string; onchange?: (write: () => Promise<unknown>) => Promise<unknown>
  } = $props()

  type Info = { path: string; change: api.AgentChange; hunks: Hunk[] }
  let info = $state.raw<Info | null>(null)
  let error = $state('')
  let busy = $state(false)
  let now = $state(new Date())
  let asked = 0
  let gone = false
  onDestroy(() => (gone = true))

  const lines = (s: string) => stripFrontmatter(s).split(/\r?\n/)
  const find = async (path: string) => (await api.agentChanges()).find((c) => c.path === path)

  async function load(d: api.Doc) {
    const n = ++asked, path = d.card.path
    try {
      const change = await find(path)
      let next: Info | null = null
      if (change && change.revision === d.revision) {
        let hunks: Hunk[] = []
        // ponytail: files over 1 MB get the bar without marks; raise if long notes need it
        if (body !== undefined && change.base && d.content.length < 1 << 20) {
          const old = await api.versionContent(path, change.base)
          if (old.length < 1 << 20) hunks = diffLines(lines(old), lines(d.content)) ?? []
        }
        next = { path, change, hunks }
      }
      if (n === asked) { info = next; now = new Date() }
    } catch (e) { if (n === asked) { info = null; error = String(e) } }
  }
  $effect(() => { void doc.revision; error = ''; load(doc) })
  $effect(() => {
    const t = setInterval(() => (now = new Date()), 30_000)
    return () => clearInterval(t)
  })

  // Never mark an older file's lines on a newer one.
  const cur = $derived(info && info.path === doc.card.path && info.change.revision === doc.revision ? info : null)
  const view = $derived(body === undefined ? null : renderMarked(body, cur?.hunks ?? []))
  const firstMark = $derived(view?.parts.findIndex((p) => p.edited || p.items.some((i) => i.removed)) ?? -1)
  const headAt = $derived(firstMark >= 0 ? firstMark : view?.tail ? view.parts.length : -1)
  const verb = $derived(!cur ? '' : !cur.change.base ? 'created this'
    : cur.hunks.length && cur.hunks.every((h) => !h.removed.join('').trim()) ? 'added this' : 'changed this')

  let article = $state<HTMLElement>()
  $effect(() => { void view; void cur; if (article) fixRefs(article, doc.card.path) })

  let head = $state<HTMLElement>()
  let headSeen = $state(true)
  $effect(() => {
    if (!head) { headSeen = true; return }
    const o = new IntersectionObserver(([e]) => (headSeen = e.isIntersecting))
    o.observe(head)
    return () => o.disconnect()
  })
  function jump() {
    head?.scrollIntoView({ block: 'center' })
    head?.querySelector('button')?.focus({ preventScroll: true })
  }

  async function act(undo: boolean) {
    const path = doc.card.path
    busy = true
    error = ''
    try {
      const write = async () => {
        if (!undo) return api.keepChange(path)
        // Saving first may have put the person's own text on top; undoing then would throw it away.
        if (!(await find(path))) throw `${path} was edited after the agent's change, so there is nothing safe to undo. Restore from Versions instead.`
        return api.undoChange(path)
      }
      await (onchange ? onchange(write) : write())
    } catch (e) { error = String(e) }
    if (gone) return // Undo can take the file, and this view, with it
    busy = false
    await load(doc)
  }
</script>

{#snippet who(cls: string, jumps = false)}
  <div class={['who', cls]}>
    <span>{agentName(cur!.change.by)} {verb} <time datetime={cur!.change.at}>{since(new Date(cur!.change.at), now)}</time></span>
    {#if jumps}<button onclick={jump}>Jump to it</button>{/if}
    <button disabled={busy} onclick={() => act(false)}>Keep</button>
    <button disabled={busy} onclick={() => act(true)}>Undo</button>
  </div>
{/snippet}

{#snippet removed(text: string)}
  <details class="removed"><summary>Removed</summary><pre>{text}</pre></details>
{/snippet}

{#if body === undefined}
  {#if cur}{@render who('bar')}{/if}
  {#if error}<p class="who-error" role="alert">{error}</p>{/if}
{:else}
  {#if cur && head && !headSeen}
    <div class="stuck">{@render who('bar', true)}</div>
  {/if}
  <article class="prose" bind:this={article}>
    {#if error}<p class="who-error" role="alert">{error}</p>{/if}
    {#if cur && headAt < 0}<div bind:this={head}>{@render who('')}</div>{/if}
    {#each view!.parts as part, i (i)}
      <div class={{ edited: cur && part.edited }}>
        {#if cur && i === headAt}<div bind:this={head}>{@render who('')}</div>{/if}
        {#each part.items as item, j (j)}
          {#if cur && item.removed}{@render removed(item.removed)}{/if}
          {@html item.html}
        {/each}
      </div>
    {/each}
    {#if cur && view!.tail}
      {#if headAt === view!.parts.length}<div bind:this={head}>{@render who('')}</div>{/if}
      {@render removed(view!.tail)}
    {/if}
  </article>
{/if}

<style>
  .who { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; font: 600 14.5px/1.3 var(--ui); color: var(--agent); margin-bottom: 8px; }
  .who span { flex: 1; min-width: 12ch; }
  .who button { padding: 4px 10px; border-radius: 7px; font-weight: 700; color: var(--agent); }
  .who button:hover { background: var(--sheet); }
  .bar { flex: none; margin: 0; padding: 6px 16px; background: var(--agent-soft); box-shadow: inset 5px 0 0 var(--agent); }
  /* Takes no height, so showing it never moves the text underneath. */
  .stuck { position: sticky; top: 0; height: 0; z-index: 2; }
  .who-error { margin: 0; padding: 6px 16px; font: 600 14.5px/1.3 var(--ui); color: var(--danger); }
  .removed { margin: 0 0 12px; font: 600 14.5px/1.4 var(--ui); color: var(--agent); }
  .removed summary { cursor: pointer; }
  .removed pre { margin: 6px 0 0; max-height: 240px; overflow: auto; padding: 8px 12px; border-radius: 8px; background: var(--sheet-2); color: var(--ink-2); font: 13px/1.55 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
