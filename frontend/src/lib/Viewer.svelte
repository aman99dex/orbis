<script module lang="ts">
  // Where to scroll once a followed link's note is on screen; outlives this component.
  let pending: { from: string; path: string | null; hash: string; at: number } | null = null
</script>

<script lang="ts">
  import { tick, untrack } from 'svelte'
  import * as api from './api'
  import { headings, stripFrontmatter, resolvePath } from './md'
  import Outline from './Outline.svelte'
  import { bodyOffset, frontmatterLength, slug, toggleTask } from './changes'
  import { blockButtons } from './run.svelte'
  import { blockEnding, keepOutput, type Block } from './runPlan'
  import { hideComments } from './obsidian'
  import { markUnseen } from './enhance'
  import Changes from './Changes.svelte'

  let { doc, epoch = 0, shows = 0, onopen, onwiki, onexternal, onchange }: {
    doc: api.Doc; epoch?: number; shows?: number; onopen: (p: string) => void; onwiki: (name: string) => void; onexternal: (url: string) => void
    onchange?: (write: () => Promise<unknown>) => Promise<unknown>
  } = $props()

  // Ticking a box rewrites the file before App has reloaded it: show that copy until it does.
  let local = $state.raw<{ of: api.Doc; rev: string; content: string; revision: string } | null>(null)
  const shown = $derived(local && local.of === doc && local.rev === doc.revision
    ? { ...doc, content: local.content, revision: local.revision } : doc)

  const path = $derived(doc.card.path)
  const ext = $derived(path.split('.').pop()!.toLowerCase())
  const kind = $derived(
    ['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg', 'bmp', 'avif'].includes(ext) ? 'image'
    : ext === 'pdf' ? 'pdf'
    : ['html', 'htm'].includes(ext) ? 'html'
    : !doc.text ? 'binary'
    : ['md', 'markdown'].includes(ext) ? 'md' : 'text')
  const body = $derived(kind === 'md' ? stripFrontmatter(shown.content) : '')

  // WebKitGTK has no PDF viewer of its own.
  const linux = /Linux/.test(navigator.userAgent) && !/Android/.test(navigator.userAgent)
  const files = /Win/.test(navigator.userAgent) ? 'File Explorer' : /Mac/.test(navigator.userAgent) ? 'Finder' : 'files'

  let root = $state<HTMLElement>()
  let error = $state('')

  function jumpTo(hash: string) {
    const find = (id: string) => root?.querySelector(`[id="h-${CSS.escape(id)}"]`)
    let h = hash
    try { h = decodeURIComponent(hash) } catch {}
    ;(find(h) ?? find(slug(h)))?.scrollIntoView({ block: 'start' })
  }
  let last = ''
  $effect(() => {
    void shows // a link on the other side may lead to a heading in the note that is here already
    const p = path, same = p === last
    if (same && (!pending || pending.from === p)) return
    last = p
    if (!same) error = ''
    tick().then(() => {
      const go = pending && Date.now() - pending.at < 5000 && pending.from !== p && (pending.path === null || pending.path === p) ? pending.hash : ''
      pending = null
      if (go) jumpTo(go)
      else if (!same) root?.scrollIntoView({ block: 'start' })
    })
  })

  async function tickBox(box: HTMLInputElement) {
    const on = box.checked, d = shown, of = doc, rev = doc.revision
    const next = toggleTask(d.content, bodyOffset(d.content) + Number(box.dataset.line), on)
    if (next === null) { box.checked = !on; return }
    error = ''
    try {
      const revision = await api.saveContent(path, next, d.revision)
      local = { of, rev, content: next, revision }
      // The block is drawn again, so hand the keyboard back to the new box.
      await tick()
      if (!box.isConnected) root?.querySelector<HTMLElement>(`input[data-line="${box.dataset.line}"]`)?.focus({ preventScroll: true })
    } catch (e) {
      box.checked = !on
      if (!String(e).startsWith('CONFLICT')) { error = String(e); return }
      error = 'This note changed on disk, so it was reloaded. Tick the box again.'
      if (String(e).includes('Another text saved')) error = `${e}. ${error}` // it names the file that text is in
      const fresh = await api.openDoc(path)
      local = { of, rev, content: fresh.content, revision: fresh.revision }
    }
  }
  let saving: Promise<unknown> = Promise.resolve()

  async function copy(button: HTMLElement) {
    try {
      await navigator.clipboard.writeText(button.nextElementSibling!.textContent ?? '')
      button.textContent = 'Copied'
    } catch { button.textContent = 'Could not copy' }
    setTimeout(() => (button.textContent = 'Copy'), 1500)
  }

  // Run buttons on the note's own code blocks, added to the drawn page (and again when it is redrawn).
  // Embedded notes get none: their output would have to go into another file.
  const blocksOf = () => [...root?.querySelectorAll<HTMLElement>('.prose .code > pre > code') ?? []].filter((c) => !c.closest('.embed'))
  const langOf = (code: Element) => code.className.match(/(?:^| )language-(\S+)/)?.[1] ?? ''
  function blockOf(code: Element): Block | null {
    const lang = langOf(code), text = code.textContent ?? ''
    const same = blocksOf().filter((c) => langOf(c) === lang && c.textContent === text)
    const nth = same.indexOf(code as HTMLElement)
    const ending = blockEnding(lang), no = blocksOf().filter((c) => blockEnding(langOf(c)) === ending).indexOf(code as HTMLElement) + 1
    return nth < 0 ? null : { lang, code: text, nth, no }
  }
  async function keep(b: Block, output: string) {
    let done = false
    await onchange!(async () => {
      const d = await api.openDoc(path)
      const next = keepOutput(d.content, frontmatterLength(d.content), b, output, hideComments)
      if (next === null) throw 'The code block has changed since it ran. Run it again.'
      await api.saveContent(path, next, d.revision)
      done = true
    })
    // App has said why, in its own bar.
    if (!done) throw 'The note couldn’t be saved, so the output was not written.'
  }
  $effect(() => {
    if (kind !== 'md' || !root) return
    const at = root, note = path // another note in the same reader starts over
    const add = () => {
      for (const code of blocksOf()) {
        const box = code.parentElement!.parentElement!
        if (!blockEnding(langOf(code)) || box.querySelector(':scope > .run-block')) continue
        const buttons = blockButtons(note, () => blockOf(code), keep)
        box.append(buttons)
        buttons.refresh()
      }
    }
    untrack(add)
    const watch = new MutationObserver(add)
    watch.observe(at, { childList: true, subtree: true })
    return () => { watch.disconnect(); for (const e of at.querySelectorAll('.run-block')) e.remove() }
  })

  function click(e: MouseEvent) {
    const t = e.target as HTMLElement
    // One write at a time, so a second tick is made against the first one's revision.
    if (t instanceof HTMLInputElement && t.dataset.line !== undefined) { saving = saving.then(() => tickBox(t)); return }
    if (t.classList.contains('copy')) { copy(t); return }
    const a = t.closest('a')
    if (!a) return
    e.preventDefault()
    const href = a.getAttribute('href') || ''
    const [target, hash = ''] = href.split(/#(.*)/)
    if (/^https?:/i.test(href)) onexternal(href)
    else if (href.startsWith('#')) jumpTo(hash)
    else if (target.startsWith('orbis-wiki:')) {
      pending = hash ? { from: path, path: null, hash, at: Date.now() } : null
      onwiki(decodeURIComponent(target.slice(11)))
    } else {
      const p = resolvePath(path, href)
      if (!p) return
      if (p === path) { jumpTo(hash); return }
      pending = hash ? { from: path, path: p, hash, at: Date.now() } : null
      onopen(p)
    }
  }
</script>

{#if kind === 'md'}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="reader" bind:this={root} onclick={click}>
    {#if error}<p class="note" role="alert">{error}</p>{/if}
    <div class="pin"><Outline items={headings(body)} onjump={(h) => jumpTo(h.id.slice(2))} /></div>
    <Changes doc={shown} {body} {onchange} />
  </div>
{:else if kind === 'text'}
  <div bind:this={root}>
    <Changes {doc} {onchange} />
    <pre class="text" {@attach (el) => { el.textContent = doc.content.replace(/^\uFEFF/, ''); markUnseen(el, /[\u061c\u200b\u200e\u200f\u202a-\u202e\u2060-\u2069\ufeff]/g) }}></pre>
  </div>
{:else}
  <div class="column" bind:this={root}>
    <Changes {doc} {onchange} />
    <div class="frame">
      <!-- the URL doesn't change with the file or the block-external setting, so either has to remount it -->
      {#key `${doc.revision} ${epoch}`}
        {#if kind === 'html'}
          <iframe title={doc.card.title} src={api.vaultURL(path)} sandbox="allow-scripts allow-popups allow-forms allow-modals"></iframe>
        {:else if kind === 'image'}
          <div class="img"><img src={api.vaultURL(path)} alt={doc.card.summary || doc.card.title} /></div>
        {:else if kind === 'pdf' && linux}
          {#await import('./Pdf.svelte') then pdf}<pdf.default url={api.vaultURL(path)} />{/await}
        {:else if kind === 'pdf'}
          <iframe title={doc.card.title} src={api.vaultURL(path)}></iframe>
        {:else}
          <div class="other">
            <h2>Orbis can't show this file here</h2>
            {#each api.WHY[doc.why ?? 'binary'] as line (line)}<p>{line}</p>{/each}
            <p class="path">{path}</p>
            <button class="primary" onclick={() => api.reveal(path).catch((e) => (error = String(e)))}>Show in {files}</button>
            {#if error}<p role="alert">{error}</p>{/if}
          </div>
        {/if}
      {/key}
    </div>
  </div>
{/if}

<style>
  .reader { min-height: 100%; }
  .pin { position: sticky; top: 0; height: 0; z-index: 3; }
  .note { margin: 0; padding: 8px 16px; font-size: 15px; background: var(--agent-soft); }
  .column { position: absolute; inset: 0; display: flex; flex-direction: column; }
  .frame { flex: 1; min-height: 0; position: relative; }
  iframe { position: absolute; inset: 0; width: 100%; height: 100%; border: 0; background: #fff; }
  .img, .other { position: absolute; inset: 0; overflow: auto; display: flex; padding: 24px; }
  .img img { margin: auto; max-width: 100%; max-height: 100%; object-fit: contain; border-radius: 8px; }
  .other { flex-direction: column; align-items: center; text-align: center; gap: 8px; }
  .other h2 { margin: auto 0 0; font-size: 24px; font-weight: 700; }
  .other p { margin: 0; max-width: 60ch; color: var(--ink-2); }
  .other .path { font: 13px var(--mono); overflow-wrap: anywhere; max-width: 100%; }
  .other button { margin: 8px 0 auto; padding: 8px 18px; }
  .text { max-width: 860px; margin: 0 auto; padding: 18px 32px 90px; font: 14px/1.65 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
