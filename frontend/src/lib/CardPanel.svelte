<script lang="ts">
  import { untrack } from 'svelte'
  import * as api from './api'
  import { agentName, ago, frontmatterLength, keepEdits } from './changes'
  import Props from './Props.svelte'
  import Backlinks from './Backlinks.svelte'

  let { doc, onopen, onsave, onprop, onleaveprop, onrestore, ondelete }: {
    doc: api.Doc; onopen: (p: string) => void; onsave: (card: api.Card) => Promise<boolean>; onprop: (key: string, value: api.Value | null) => void; onleaveprop: (path: string, key: string, value: api.Value) => Promise<boolean>; onrestore: (id: string) => void; ondelete: (p: string) => void
  } = $props()

  let title = $state(''), summary = $state(''), tags = $state<string[]>([]), tag = $state(''), project = $state('')
  let hood = $state<{ card: api.Card; why: string; link: boolean }[]>([])
  let versions = $state<string[]>([])
  let change = $state<api.AgentChange | null>(null)

  $effect(() => {
    void doc.revision
    const path = doc.card.path
    api.history(path).then((v) => (versions = v ?? [])).catch(() => (versions = []))
    api.agentChanges().then((all) => (change = all.find((c) => c.path === path) ?? null)).catch(() => (change = null))
  })
  function versionDate(id: string) {
    const m = id.match(/^(\d{4})(\d\d)(\d\d)T(\d\d)(\d\d)(\d\d)/)
    return m ? new Date(Date.UTC(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +m[6])) : null
  }

  // For Markdown the file says whether a person wrote the summary; other types can't be told apart.
  const taken = $derived(/\.(md|markdown)$/i.test(doc.card.path) &&
    !/^summary:[ \t]*\S/m.test(doc.content.slice(0, frontmatterLength(doc.content))))
  const written = $derived(taken ? '' : doc.card.summary)

  // A different file resets the form. The same file reloading keeps what is typed and not saved.
  let loaded: { path: string; title: string; summary: string; tags: string[]; project: string } | null = null
  $effect(() => {
    const c = doc.card, next = { path: c.path, title: c.title, summary: written, tags: [...(c.tags ?? [])], project: c.project ?? '' }
    untrack(() => {
      const same = loaded?.path === next.path
      const now = keepEdits({ path: next.path, title, summary, tags: [...tags], project }, same ? loaded : null, next)
      title = now.title; summary = now.summary; tags = now.tags; project = now.project
      if (!same) tag = ''
      loaded = next
    })
  })

  $effect(() => {
    void doc.revision
    const c = doc.card
    api.neighbors(c.path, 1).then((h) => {
      const why = new Map<string, string>()
      const linked = new Set<string>()
      for (const e of h.edges ?? []) {
        if (e.kind === 'link') {
          if (e.from === c.path) { why.set(e.to, 'Linked from here'); linked.add(e.to) }
          else if (e.to === c.path) { linked.add(e.from); if (!why.has(e.from)) why.set(e.from, 'Links here') }
        } else if (e.from !== c.path && !why.has(e.from)) {
          const [k, v] = e.to.split(/:(.*)/)
          why.set(e.from, k === 'tag' ? `Shares tag ${v}` : k === 'project' ? 'Same project' : 'Same agent session')
        }
      }
      if (c.path !== doc.card.path) return
      hood = (h.cards ?? []).slice(1).map((card) => ({ card, why: why.get(card.path) ?? '', link: linked.has(card.path) }))
    }).catch(() => (hood = []))
  })

  // Direct links sit on the inner orbit, everything else on the outer one.
  const dots = $derived.by(() => {
    const near = hood.slice(0, 12)
    return near.map((h) => {
      const ring = near.filter((o) => o.link === h.link)
      const t = (2 * Math.PI * ring.indexOf(h)) / ring.length + (h.link ? -0.5 : 2.4)
      const [rx, ry] = h.link ? [54, 22] : [104, 46]
      return { ...h, x: 122 + rx * Math.cos(t), y: 66 + ry * Math.sin(t) }
    })
  })

  function addTag() {
    for (const t of tag.split(',').map((t) => t.trim()).filter(Boolean)) if (!tags.includes(t)) tags.push(t)
    tag = ''
  }
  // Text still in the tag box counts: saving must not drop it.
  const allTags = $derived([...new Set([...tags, ...tag.split(',').map((t) => t.trim()).filter(Boolean)])])
  const dirty = $derived(title !== doc.card.title || summary !== written ||
    allTags.join(',') !== (doc.card.tags ?? []).join(',') || project !== (doc.card.project ?? ''))
  // App calls this on every way out, so what was typed is on disk first. False: it could not be saved.
  let saving: Promise<boolean> | null = null
  let properties = $state<Props>()
  export async function flush(): Promise<boolean> {
    if (saving) return (await saving) && flush() // typed since that save began
    const half = properties?.typed()
    if (half && !(await onleaveprop(doc.card.path, ...half))) return false
    if (!dirty) return true
    const card = { ...doc.card, title, summary, tags: allTags, project }
    addTag()
    return (saving = onsave(card).finally(() => (saving = null)))
  }
  export function unsaved() { return dirty || !!properties?.typed() }

  const by = $derived(doc.card.created_by && doc.card.created_by !== 'human' ? agentName(doc.card.created_by) : 'a person')
  const size = $derived(doc.size < 1024 ? `${doc.size} B` : doc.size < 1 << 20 ? `${(doc.size / 1024).toFixed(1)} KB` : `${(doc.size / (1 << 20)).toFixed(1)} MB`)
</script>

{#snippet node(x: number, y: number, d: (typeof dots)[number])}
  <circle cx={x} cy={y} r="7" class:far={!d.link} role="button" tabindex="0" aria-label="Open {d.card.title}"
    onclick={() => onopen(d.card.path)} onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); onopen(d.card.path) } }}>
    <title>{d.card.title}</title>
  </circle>
{/snippet}

<aside aria-label="Card">
  <form onsubmit={(e) => { e.preventDefault(); addTag(); flush() }}>
    <input class="title" aria-label="Title" bind:value={title} />

    <h4><label for="card-summary">Summary</label></h4>
    <textarea id="card-summary" bind:value={summary} rows="3" placeholder={taken && doc.card.summary ? doc.card.summary : 'What this is and when it is useful. Agents read this first.'}></textarea>

    <h4>Tags</h4>
    <div class="tags">
      {#each tags as t (t)}
        <span class="tag">{t}<button type="button" aria-label="Remove tag {t}" onclick={() => (tags = tags.filter((x) => x !== t))}>×</button></span>
      {/each}
      <input aria-label="Add a tag" placeholder="Add a tag" size="9" bind:value={tag}
        onkeydown={(e) => { if (e.key === 'Enter' && tag.trim()) { e.preventDefault(); addTag() } }} />
    </div>

    <h4><label for="card-project">Project</label></h4>
    <input id="card-project" bind:value={project} placeholder="None" />

    {#if dirty}<button type="submit" class="primary save">Save changes</button>{/if}
  </form>

  {#if /\.(md|markdown)$/i.test(doc.card.path)}
    {#key doc.card.path}<Props bind:this={properties} props={doc.props ?? {}} onset={onprop} />{/key}
  {/if}
  <Backlinks {doc} {onopen} />

  <h4>Connected to</h4>
  {#if hood.length === 0}
    <p>No links, shared tags or session yet.</p>
  {:else}
    <svg class="mini" viewBox="0 0 244 132" role="group" aria-label="Connected files">
      <ellipse cx="122" cy="66" rx="104" ry="46" /><ellipse cx="122" cy="66" rx="54" ry="22" />
      <circle class="me" cx="122" cy="66" r="13" />
      {#each dots as d (d.card.path)}{@render node(d.x, d.y, d)}{/each}
    </svg>
    <ul>
      {#each hood as h (h.card.path)}
        <li><button class="row" onclick={() => onopen(h.card.path)} title={h.why}>
          <span class="t">{h.card.title}</span><span class="side">{h.why}</span>
        </button></li>
      {/each}
    </ul>
  {/if}

  <h4>Versions</h4>
  {#if versions.length === 0}
    <p>Earlier copies show up here after the first change.</p>
  {:else}
    <ul>
      {#each versions as v (v)}
        {@const at = versionDate(v)}
        {@const theirs = change?.base === v}
        <li class="version">
          {#if theirs}<span class="dot agent"></span>{/if}
          <span class="t">{theirs ? `Before ${agentName(change!.by)}` : 'Earlier copy'}</span>
          <time class="side" datetime={at?.toISOString()} title={at?.toLocaleString()}>{at ? ago(at) : v}</time>
          <button class="restore" onclick={() => onrestore(v)} aria-label="Restore the copy from {at?.toLocaleString() ?? v}">Restore</button>
        </li>
      {/each}
    </ul>
  {/if}

  <h4>Details</h4>
  <dl>
    <dt>Created by</dt><dd>{by}</dd>
    <dt>Updated</dt><dd>{ago(new Date(doc.card.updated))}</dd>
    <dt>Size</dt><dd>{size}</dd>
    <dt>File</dt><dd>{doc.card.path}</dd>
    {#if doc.card.session}<dt>Session</dt><dd>{doc.card.session}</dd>{/if}
  </dl>

  <button class="danger" onclick={() => ondelete(doc.card.path)}>Move to recycle bin</button>
</aside>

<style>
  aside { width: 280px; height: 100%; min-height: 0; overflow-y: auto; overflow-x: hidden; border-left: 1px solid var(--line); padding: 14px 18px 24px; font-size: 15px; scrollbar-width: thin; }
  h4 { font-size: 15px; font-weight: 700; margin: 20px 0 6px; }
  p { margin: 0; color: var(--ink-2); }
  /* Fields read as text until you touch them. */
  input, textarea { display: block; width: calc(100% + 12px); margin: 0 -6px; padding: 3px 6px; background: transparent; border: 1.5px solid transparent; border-radius: 7px; color: var(--ink-2); }
  input:hover, textarea:hover { border-color: var(--line); }
  input:focus, textarea:focus { border-color: var(--agent); color: var(--ink); background: var(--sheet); }
  input::placeholder, textarea::placeholder { color: var(--ink-2); opacity: 1; }
  textarea { resize: vertical; line-height: 1.45; field-sizing: content; min-height: 3lh; max-height: 12lh; }
  .title { font-size: 18px; font-weight: 700; color: var(--ink); }
  .tags { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; }
  .tags input { width: auto; flex: 1; min-width: 9ch; margin: 0; font-size: 14px; }
  .tag { display: inline-flex; align-items: center; gap: 2px; padding: 2px 4px 2px 10px; border-radius: 99px; background: var(--sheet-2); font-weight: 600; font-size: 14px; }
  .tag button { padding: 0 5px; border-radius: 99px; color: var(--ink-2); line-height: 1.2; }
  .save { margin-top: 14px; }
  .mini { width: 100%; height: 132px; display: block; margin-bottom: 4px; }
  ellipse { fill: none; stroke: var(--chrome-2); stroke-width: 2; }
  .mini circle { fill: var(--agent); cursor: pointer; }
  .mini circle.far { fill: var(--ink-3); }
  .mini circle.me { fill: var(--btn); cursor: default; }
  .mini circle[role="button"]:hover, .mini circle:focus-visible { stroke: var(--ink); stroke-width: 2.5; }
  ul { list-style: none; margin: 0; padding: 0; }
  .row, .version { display: flex; align-items: center; gap: 8px; min-height: 32px; }
  .row { width: calc(100% + 12px); margin: 0 -6px; padding: 0 6px; text-align: left; font-weight: 500; }
  .t { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .side { color: var(--ink-2); font-size: 13.5px; white-space: nowrap; max-width: 55%; overflow: hidden; text-overflow: ellipsis; }
  .version .t { white-space: normal; line-height: 1.25; }
  .restore { padding: 2px 6px; font-size: 13.5px; color: var(--agent); }
  dl { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 4px 12px; margin: 0; font-size: 14px; }
  dt, dd { margin: 0; color: var(--ink-2); overflow-wrap: anywhere; }
  dd { color: var(--ink); }
  .danger { display: block; margin: 24px 0 0 -8px; padding: 6px 8px; color: var(--danger); }
  /* Narrow: the panel lies over the note instead of beside it, under the tools bar and its button. */
  @media (max-width: 900px) { aside { position: absolute; z-index: 15; top: 48px; right: 0; bottom: 0; height: auto; background: var(--sheet); box-shadow: -10px 0 28px #17122b33; } }
</style>
