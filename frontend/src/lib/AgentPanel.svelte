<script lang="ts">
  import { onMount, tick } from 'svelte'
  import * as api from './api'
  import { answer, askAgain, chat, check, ENDS, FIRST, HELPER, install, lines, newChat, outcome, send, signIn, stop, waiting, working, type Change } from './acp.svelte'
  import { bits, render, visible } from './acpText'
  import Icon from './Icon.svelte'
  import { fail, typed } from './jobs'

  let { folder, onopen, onclose }: { folder: string; onopen: (path: string) => void; onclose: () => void } = $props()
  let panel = $state<HTMLElement>(), log = $state<HTMLElement>(), height = $state(0), box = $state<HTMLTextAreaElement>()
  /** How many lines of a long change are drawn. */
  let drawn = $state<Record<number, number>>({})
  const SOME = 600

  onMount(() => { check().catch(fail); box?.focus() })

  // Follows what is new, unless the person scrolled up to read.
  // A window that changes size scrolls it too, which isn't the person's doing.
  let end = true, tall = 0
  const follow = () => {
    if (!log) return
    if (log.clientHeight === tall) end = log.scrollHeight - log.scrollTop - tall < 40
    tall = log.clientHeight
  }
  $effect(() => {
    const last = chat.items[chat.items.length - 1]
    void [chat.items.length, last?.kind === 'claude' && last.text.length, chat.doing, chat.need, height]
    tick().then(() => { if (end && log) log.scrollTop = log.scrollHeight })
  })

  // What had the keyboard may go away or stop working (Stop, Accept, a box about setup). Without this
  // the keyboard would start over at the top of the window.
  $effect.pre(() => {
    void [chat.now, chat.need, chat.always, chat.items.length, chat.items.map((i) => i.kind === 'change' && i.how).join()]
    if (!panel?.contains(document.activeElement)) return
    tick().then(() => { const a = document.activeElement; if (!a || a === document.body || a.matches(':disabled')) box?.focus() })
  })
  function look() { box?.focus(); check(true).catch(fail) }
  function escape(e: KeyboardEvent) {
    if (e.key !== 'Escape' || e.defaultPrevented || e.isComposing || document.querySelector('dialog[open], [role=menu]')) return
    e.preventDefault(); e.stopPropagation()
    onclose() // a change that waits goes on waiting
  }
  function keys(e: KeyboardEvent) {
    if (e.key !== 'Enter' || e.shiftKey || e.isComposing) return
    e.preventDefault()
    if (!e.repeat) { end = true; send().catch(fail) }
  }
  /** A held Enter from elsewhere must not press what it lands on. */
  const once = (e: KeyboardEvent) => { if (e.repeat) e.preventDefault() }
  /** Links in Claude's words open outside, and only on a click. */
  function link(e: MouseEvent) {
    const a = (e.target as Element).closest('a')
    if (!a) return
    e.preventDefault()
    if (e.button < 2) api.openExternal(a.href).catch(fail)
  }
</script>

{#snippet shown(text: string, ends = false)}{#each bits(text, ends) as b, i (i)}{#if b.hidden}<span class="hidden">{b.text}</span>{:else}{b.text}{/if}{/each}{/snippet}

{#snippet card(c: Change)}
  <section class="change" class:open={c.how === 'open'} aria-label="{c.made ? 'New file' : 'Change'} {visible(c.path)}">
    <h3>
      {c.made ? 'New file' : 'Change'}
      <button class="path" onclick={() => onopen(c.path)} disabled={c.made && c.how !== 'written'}>{#each c.path.split('/') as part, n (n)}{n ? '/' : ''}<bdi>{@render shown(part)}</bdi>{/each}</button>
      <span class="count"><span class="sr">{lines(c)}</span><span aria-hidden="true"><ins>+{c.added}</ins> <del>−{c.removed}</del></span></span>
    </h3>
    {#snippet diff()}
      {@const max = drawn[c.key] ?? SOME}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="diff" role="region" aria-label="Lines that change in {visible(c.path)}" tabindex="0">
        {#each c.rows.slice(0, max) as r, n (n)}
          {#if 'gap' in r}<p class="gap">{r.gap} lines stay the same</p>
          {:else}<p class:add={r.sign === '+'} class:cut={r.sign === '-'}><span class="sign">{#if r.sign !== ' '}<span class="sr">{r.sign === '+' ? 'Added:' : 'Removed:'}</span>{/if}<span aria-hidden="true">{r.sign}</span></span><span class="line">{@render shown(r.text, r.sign !== ' ')}</span></p>{/if}
        {/each}
      </div>
      {#if c.rows.length > max}
        <p class="more">{c.rows.length - max} more lines aren’t shown yet. <button onclick={() => (drawn[c.key] = max + 5 * SOME)}>Show more</button></p>
      {/if}
    {/snippet}
    {#if c.how === 'open'}
      {@render diff()}
      {#if c.ends}<p class="ends">{ENDS}</p>{/if}
      {#if c.problem}<p class="problem">{c.problem}</p>{/if}
      <div class="answer">
        <button class="primary" disabled={c.soon} onkeydown={once} onclick={() => answer(c, true)}>Accept</button>
        <button class="other" onkeydown={once} onclick={() => answer(c, false)}>Reject</button>
        <label><input type="checkbox" bind:checked={c.always} /> When I accept, stop asking in this folder</label>
      </div>
    {:else}
      <p class="how" class:problem={c.how === 'differs' || c.how === 'failed'}>{outcome(c)}</p>
      <details><summary>Show the change</summary>{@render diff()}</details>
    {/if}
  </section>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside class="claude" class:asking={waiting()} aria-label="Claude Code" bind:this={panel} onkeydown={escape}>
  <header>
    <h2>Claude Code <span>· {folder}</span></h2>
    <button onclick={() => { newChat(); box?.focus() }} disabled={!chat.items.length}>New chat</button>
    <button class="x" aria-label="Close" title="Close" onclick={onclose}><Icon name="close" /></button>
  </header>

  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="log" bind:this={log} bind:clientHeight={height} onscroll={follow} role="region" aria-label="Chat" tabindex="0">
    {#if !chat.items.length}
      <p class="hint">Ask Claude about these notes, or for a change. It can read this folder. You see each change before it is written.</p>
      <p class="hint">What Claude reads is sent to Anthropic, as when you use Claude Code in a terminal.</p>
    {/if}
    {#each chat.items as item, i (item.kind === 'change' ? `c${item.key}` : i)}
      {#if item.kind === 'you'}
        <p class="who">You</p>
        <p class="you">{item.text}</p>
      {:else if item.kind === 'claude'}
        {#if chat.items[i - 1]?.kind !== 'claude'}<p class="who">Claude</p>{/if}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="words" onclick={link} onauxclick={link}>{@html render(item.text)}</div>
      {:else if item.kind === 'note'}
        <p class="note">{@render shown(item.text)}</p>
      {:else if item.kind === 'change'}
        {@render card(item)}
      {/if}
    {/each}

    {#if chat.need === 'claude'}
      <div class="need">
        <p>{FIRST.claude}</p>
        <button class="other" onclick={() => api.openExternal('https://code.claude.com/docs/en/setup').catch(fail)}>How to install it</button>
        <button class="other" onclick={look}>Check again</button>
        {#if chat.still}<p>Still not found.</p>{/if}
      </div>
    {:else if chat.need === 'helper'}
      <div class="need">
        <p>{FIRST.helper} It is missing, or you have another version. It needs Node 22 or newer. Installing runs this in a terminal where you can watch:</p>
        <code>{typed(HELPER)}</code>
        <button class="primary" onkeydown={once} onclick={() => install().catch(fail)}>Install the helper</button>
        <button class="other" onclick={() => api.openExternal('https://nodejs.org/en/download').catch(fail)}>Get Node</button>
        <button class="other" onclick={look}>Check again</button>
        {#if chat.still}<p>Still not found.</p>{/if}
      </div>
    {:else if chat.need === 'signin'}
      <div class="need">
        <p>{FIRST.signin} Open it in a terminal and sign in there (type /login if it doesn’t ask), then send your message again. Orbis never sees your password or key.</p>
        <button class="primary" onkeydown={once} onclick={() => signIn().catch(fail)}>Open Claude Code to sign in</button>
      </div>
    {/if}
  </div>

  {#if chat.always}
    <p class="always">Changes in this folder are accepted without asking. <button class="other" onclick={askAgain}>Ask me again</button></p>
  {/if}
  <form onsubmit={(e) => { e.preventDefault(); end = true; box?.focus(); send().catch(fail) }}>
    {#if working()}<p class="doing">{chat.now === 'starting' ? 'Starting Claude Code…' : chat.now === 'stopping' ? 'Stopping…' : waiting() ? 'Waiting for your answer above' : chat.doing || 'Working…'}</p>{/if}
    <textarea bind:this={box} bind:value={chat.draft} onkeydown={keys} rows="2" aria-label="Message to Claude" placeholder="Ask for a change…"></textarea>
    {#if working()}<button type="button" class="other" disabled={chat.now === 'stopping'} onclick={() => stop()}>Stop</button>
    {:else}<button class="primary" disabled={!chat.draft.trim() || chat.need === 'claude' || chat.need === 'helper'}>Send</button>{/if}
  </form>
</aside>

<style>
  aside { display: flex; flex-direction: column; width: 380px; flex: none; height: 100%; min-height: 0; border-left: 1px solid var(--line); background: var(--sheet); font-size: 15px; }
  header { display: flex; flex: none; align-items: center; gap: 4px; height: 48px; padding: 0 10px 0 16px; border-bottom: 1px solid var(--line); }
  h2 { flex: 1; min-width: 0; margin: 0; font-size: 16px; font-weight: 700; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  h2 span { font-weight: 500; color: var(--ink-2); }
  header button { flex: none; padding: 5px 8px; }
  .x { display: flex; }
  .log { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 16px 16px; overflow-wrap: anywhere; }
  .log:focus-visible, .diff:focus-visible { outline-offset: -2.5px; }
  p { margin: 6px 0; }
  .hint, .note, .how, .more, .doing { color: var(--ink-2); }
  .who { margin: 14px 0 0; font-weight: 700; font-size: 14px; color: var(--ink-2); }
  .you { margin: 2px 0; white-space: pre-wrap; }
  .note { padding: 8px 10px; border-radius: 8px; background: var(--sheet-2); }
  .words :global(:is(h1, h2, h3, h4, h5, h6)) { margin: 12px 0 4px; font-size: 16px; font-weight: 700; }
  .words :global(p) { margin: 6px 0; }
  .words :global(:is(ul, ol)) { margin: 6px 0; padding-left: 22px; }
  .words :global(a) { color: var(--agent); }
  .words :global(pre) { overflow-x: auto; margin: 6px 0; padding: 8px 10px; border-radius: 8px; background: var(--sheet-2); }
  .words :global(code) { font: 13px/1.5 var(--mono); }
  .words :global(table) { display: block; overflow-x: auto; border-collapse: collapse; }
  .words :global(:is(td, th)) { padding: 2px 8px; border: 1px solid var(--line); }
  .words :global(blockquote) { margin: 6px 0; padding-left: 10px; border-left: 3px solid var(--line); }

  .change { margin: 10px 0; padding: 8px 10px 10px; border: 1.5px solid var(--line); border-radius: 10px; }
  .change.open { border-color: var(--agent); }
  h3 { display: flex; align-items: baseline; gap: 6px; margin: 0 0 6px; font-size: 15px; font-weight: 700; }
  .path { flex: 1; min-width: 0; padding: 0 2px; text-align: left; color: var(--agent); overflow-wrap: anywhere; }
  .path:disabled { opacity: 1; color: var(--ink); }
  .count { position: relative; flex: none; font-size: 14px; font-weight: 600; }
  .count ins, .count del { text-decoration: none; }
  .count ins { color: var(--code-text); }
  .count del { color: var(--danger); }
  .diff { max-height: min(44vh, 420px); overflow-y: auto; border-radius: 8px; background: var(--sheet-2); font: 13px/1.5 var(--mono); }
  .diff p { display: flex; margin: 0; padding: 0 8px 0 0; }
  .diff .add { background: color-mix(in srgb, var(--code-text) 16%, transparent); }
  .diff .cut { background: color-mix(in srgb, var(--danger) 16%, transparent); }
  .sign { position: relative; flex: none; width: 20px; text-align: center; user-select: none; }
  .line { flex: 1; min-width: 0; min-height: 1.5em; white-space: pre-wrap; overflow-wrap: anywhere; tab-size: 4; direction: ltr; unicode-bidi: isolate; }
  .diff .gap { padding: 2px 20px; color: var(--ink-2); font: 13px/1.5 var(--ui); border-block: 1px solid var(--line); }
  .hidden { padding: 0 3px; border-radius: 4px; background: var(--danger); color: var(--sheet); font: 11px/1.3 var(--mono); }
  .answer { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 8px; }
  .answer label { display: flex; align-items: center; gap: 6px; color: var(--ink-2); font-size: 14px; }
  .other { border: 1px solid var(--line); }
  .problem { color: var(--danger); }
  .ends { margin: 10px 0 0; }
  summary { cursor: pointer; color: var(--ink-2); font-size: 14px; }
  .need { margin-top: 10px; padding: 10px 12px; border-radius: 10px; background: var(--sheet-2); }
  .need code { display: block; margin: 8px 0; font: 13px/1.5 var(--mono); user-select: all; }
  .need button { margin-top: 4px; }

  .always { flex: none; margin: 0; padding: 8px 16px; border-top: 1px solid var(--line); background: var(--agent-soft); }
  .always button { padding: 2px 8px; border-color: var(--agent); }
  form { display: grid; flex: none; grid-template-columns: minmax(0, 1fr) auto; align-items: end; gap: 6px 8px; padding: 10px 12px 12px; border-top: 1px solid var(--line); }
  .doing { grid-column: 1 / -1; margin: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 14px; }
  textarea { resize: none; field-sizing: content; min-height: calc(2lh + 13px); max-height: calc(8lh + 13px); }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  /* No room for both panels, so this one shows; then none beside the note either, so it lies over it. */
  @media (max-width: 1500px) { :global(.row:has(> .claude) .body > aside) { display: none; } }
  @media (max-width: 1100px) { aside { position: absolute; z-index: 16; top: 48px; right: 0; bottom: 0; height: auto; max-width: 100%; box-shadow: -10px 0 28px #17122b33; } }
</style>
