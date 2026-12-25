<script lang="ts">
  import type { Props, Value } from './api'
  import { CARD_KEYS, KINDS, kindOf, parse, show, type Kind } from './props'

  let { props, onset }: { props: Props; onset: (key: string, value: Value | null) => void } = $props()

  let name = $state(''), kind = $state<Kind>('text')
  const entries = $derived(Object.entries(props))
  const taken = $derived(CARD_KEYS.includes(name.trim()) || name.trim() in props)
  const today = () => new Date().toLocaleDateString('sv')

  function add(e: SubmitEvent) {
    e.preventDefault()
    const key = name.trim()
    if (!key || taken) return
    onset(key, kind === 'checkbox' ? false : kind === 'number' ? 0 : kind === 'list' ? [] : kind === 'date' ? today() : '')
    name = ''
  }
  let touched: EventTarget | null = null // the field typed in and not reported yet
  function change(key: string, k: Kind, el: HTMLInputElement) {
    touched = null
    const v = k === 'checkbox' ? el.checked : parse(k, el.value)
    // An emptied field keeps the property; the × removes it.
    onset(key, v ?? '')
  }
  /** The value being typed, which a field only reports once it is left: a key can close the file before that. */
  export function typed(): [string, Value] | null {
    const el = document.activeElement
    if (!(el instanceof HTMLInputElement) || el !== touched || el.validity.badInput) return null
    const key = el.getAttribute('aria-label')!
    return key in props && el.value !== show(props[key]) ? [key, parse(kindOf(props[key]), el.value) ?? ''] : null
  }
</script>

<h4>Properties</h4>
{#each entries as [key, value] (key)}
  {@const k = kindOf(value)}
  <div class="prop">
    <span class="key" title={key}>{key}</span>
    {#if value !== null && typeof value === 'object' && !Array.isArray(value)}
      <span class="val">{show(value)}</span>
    {:else if k === 'checkbox'}
      <span class="val"><input type="checkbox" checked={value} aria-label={key} onchange={(e) => change(key, k, e.currentTarget)} /></span>
    {:else}
      <input class="val" type={k === 'list' ? 'text' : k} value={show(value)} aria-label={key} step="any"
        oninput={(e) => (touched = e.currentTarget)} onchange={(e) => change(key, k, e.currentTarget)} onkeydown={(e) => e.key === 'Enter' && e.currentTarget.blur()} />
    {/if}
    <button type="button" class="drop" aria-label="Remove property {key}" onclick={() => onset(key, null)}>×</button>
  </div>
{/each}
<form class="add" onsubmit={add}>
  <input aria-label="New property name" placeholder="Add a property" bind:value={name} />
  {#if name.trim()}
    <select aria-label="Property type" bind:value={kind}>{#each KINDS as k (k)}<option value={k}>{k}</option>{/each}</select>
    <button type="submit" disabled={taken}>Add</button>
  {/if}
</form>

<style>
  h4 { font-size: 15px; font-weight: 700; margin: 20px 0 6px; }
  .prop { display: flex; align-items: center; gap: 6px; min-height: 30px; }
  .key { flex: 0 0 34%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--ink-2); }
  .val { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  input.val { padding: 2px 6px; background: transparent; border-color: transparent; }
  input.val:hover { border-color: var(--line); }
  input.val:focus { border-color: var(--agent); background: var(--sheet); }
  .drop { padding: 0 6px; color: var(--ink-2); }
  .add { display: flex; gap: 4px; margin-top: 4px; }
  .add input { min-width: 0; padding: 2px 6px; font-size: 14px; }
  select { background: var(--sheet); border: 1.5px solid var(--line); border-radius: 8px; font-size: 14px; }
  .add button { padding: 2px 8px; }
</style>
