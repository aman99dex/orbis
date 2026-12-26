<script lang="ts">
  import { onMount } from 'svelte'
  import * as api from './api'
  import { modKey } from './platform'
  import Icon, { type IconName } from './Icon.svelte'

  export type Command = { label: string; icon: IconName; hint?: string; words?: string; run: () => void }
  let { cards, commands, onopen, onclose }: {
    cards: api.Card[]; commands: Command[]; onopen: (p: string, newTab?: boolean) => void; onclose: () => void
  } = $props()

  let dialog: HTMLDialogElement
  let q = $state('')
  let hits = $state<api.Card[]>([])
  let found = $state('') // the query the hits belong to
  let at = $state(0)
  let timer: ReturnType<typeof setTimeout>

  async function find(text: string) {
    const r = (await api.search(text)) ?? []
    if (text !== q.trim()) return
    hits = r; found = text
    const exact = cmds.findIndex((c) => c.label.toLowerCase() === text.toLowerCase())
    at = exact < 0 ? 0 : r.length + exact // a command's whole name means the command, whatever notes say the same
  }
  $effect(() => {
    const text = q.trim()
    clearTimeout(timer)
    at = 0
    if (text) timer = setTimeout(() => find(text), 100)
  })

  const files = $derived(q.trim() ? (found === q.trim() ? hits : []) : [...cards].sort((a, b) => b.updated.localeCompare(a.updated)).slice(0, 6))
  // A match at the start of a word of the label comes first, then of the extra search words, then anywhere.
  const cmds = $derived.by(() => {
    const text = q.trim().toLowerCase()
    const starts = (s: string) => (' ' + s.toLowerCase().replace(/[^\p{L}\p{N}’']+/gu, ' ')).includes(' ' + text)
    const rank = (c: Command) => (!text || starts(c.label) ? 0 : starts(c.words ?? '') ? 1 : c.label.toLowerCase().includes(text) ? 2 : 3)
    return commands.filter((c) => rank(c) < 3).sort((a, b) => rank(a) - rank(b))
  })
  const count = $derived(files.length + cmds.length)

  function run(i: number, newTab = false) {
    onclose()
    if (i < files.length) onopen(files[i].path, newTab)
    else cmds[i - files.length]?.run()
  }

  async function keys(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') at = count ? (at + 1) % count : 0
    else if (e.key === 'ArrowUp') at = count ? (at - 1 + count) % count : 0
    else if (e.key === 'Enter') {
      const text = q.trim(), newTab = e.ctrlKey || e.metaKey
      if (text && found !== text) { clearTimeout(timer); await find(text) } // Enter beat the debounce
      run(at, newTab)
    }
    else return
    e.preventDefault()
    document.getElementById(`hit-${at}`)?.scrollIntoView({ block: 'nearest' })
  }

  onMount(() => dialog.showModal())
</script>

<dialog bind:this={dialog} aria-label="Search or jump to" onclose={onclose} onclick={(e) => e.target === dialog && onclose()}>
  <div class="box">
    <!-- svelte-ignore a11y_autofocus -->
    <input autofocus bind:value={q} onkeydown={keys} placeholder="Search files and commands" spellcheck="false" role="combobox"
      aria-label="Search files and commands" aria-expanded="true" aria-controls="hits" aria-activedescendant={count ? `hit-${at}` : undefined} />
    <div class="list" id="hits" role="listbox" aria-label="Results">
      {#if files.length}<p role="presentation">{q.trim() ? 'Files' : 'Recent'}</p>{/if}
      {#each files as c, i (c.path)}
        <button id="hit-{i}" role="option" aria-selected={at === i} tabindex="-1" onmousemove={() => (at = i)} onclick={(e) => run(i, e.ctrlKey || e.metaKey)}>
          <Icon name={(c.type as IconName) || 'file'} /><span class="t">{c.title}</span><span class="s">{c.summary || c.path}</span>
        </button>
      {/each}
      {#if cmds.length}<p role="presentation">Commands</p>{/if}
      {#each cmds as c, i (c.label)}
        {@const n = files.length + i}
        <button id="hit-{n}" role="option" aria-selected={at === n} tabindex="-1" onmousemove={() => (at = n)} onclick={() => run(n)}>
          <Icon name={c.icon} /><span class="t">{c.label}</span><kbd>{c.hint ?? ''}</kbd>
        </button>
      {/each}
      {#if !files.length && found === q.trim() && q.trim()}<p role="status">{count ? 'No file' : 'Nothing'} matches “{q.trim()}”. This looks at the start of each file (256 KB); {modKey} Shift F looks at all of it.</p>{/if}
    </div>
  </div>
</dialog>

<style>
  dialog { width: min(620px, calc(100vw - 32px)); margin: 10vh auto auto; padding: 0; border: 0; border-radius: 14px; background: var(--sheet); color: var(--ink); box-shadow: 0 18px 60px #17122b66; }
  dialog::backdrop { background: #17122b66; }
  .box { display: flex; flex-direction: column; max-height: min(460px, 75vh); padding: 8px; }
  input { flex: none; font-size: 18px; padding: 9px 12px; }
  .list { min-height: 0; overflow-y: auto; scrollbar-width: thin; }
  p { margin: 10px 10px 4px; font-size: 14px; font-weight: 600; color: var(--ink-2); }
  button { display: flex; align-items: center; gap: 10px; width: 100%; padding: 7px 10px; text-align: left; font-weight: 500; }
  button[aria-selected="true"] { background: var(--sheet-2); box-shadow: inset 0 0 0 2px var(--agent); }
  .t { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 60%; flex: none; }
  .s { flex: 1; min-width: 0; color: var(--ink-2); font-size: 14.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  kbd { margin-left: auto; }
</style>
