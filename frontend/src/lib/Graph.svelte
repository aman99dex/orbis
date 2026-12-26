<script lang="ts">
  import { onMount } from 'svelte'
  import Graph from 'graphology'
  import Sigma from 'sigma'
  import forceAtlas2 from 'graphology-layout-forceatlas2'
  import * as api from './api'
  import { onScale } from './platform'

  let { focus, onopen }: { focus: string | null; onopen: (p: string) => void } = $props()

  const FILE_KINDS = ['note', 'page', 'artifact', 'pdf', 'image', 'file']
  let data = $state<api.GraphData | null>(null)
  let center = $state<string | null>(null)
  let depth = $state(2)
  let hubs = $state(true)
  let rings = $state<{ cx: number; cy: number; r: number[] }>({ cx: 0, cy: 0, r: [] })
  let shown = $state(0)
  let barHeight = $state(48)
  let container: HTMLDivElement
  let renderer: Sigma | null = null
  const probe = document.createElement('canvas')
  const webgl = !!(probe.getContext('webgl2') || probe.getContext('webgl'))

  $effect(() => { center = focus })

  const css = (v: string) => getComputedStyle(document.documentElement).getPropertyValue(v).trim()
  // Files are told apart by shade; agent-written ones are the blue ones.
  const tone = (kind: string) => css(!isFile(kind) ? '--soft' : kind === 'note' ? '--ink' : kind === 'file' ? '--ink-3' : '--ink-2')
  const isFile = (kind: string) => FILE_KINDS.includes(kind)

  function build(d: api.GraphData, c: string | null, maxDepth: number, withHubs: boolean) {
    const g = new Graph({ type: 'undirected' })
    for (const n of d.nodes ?? []) {
      if (!withHubs && !isFile(n.kind)) continue
      g.addNode(n.id, {
        label: isFile(n.kind) ? n.label : n.kind === 'tag' ? `#${n.label}` : n.label,
        size: isFile(n.kind) ? 6 : 3.5,
        color: n.agent ? css('--agent') : tone(n.kind),
        kind: n.kind,
      })
    }
    for (const e of d.edges ?? []) {
      if (g.hasNode(e.from) && g.hasNode(e.to) && !g.hasEdge(e.from, e.to)) g.addEdge(e.from, e.to, { size: e.kind === 'link' ? 1.2 : 0.6 })
    }

    if (c && g.hasNode(c)) {
      // Orbit layout: the focus at the centre, each hop on its own ring.
      const hop = new Map<string, number>([[c, 0]])
      const parent = new Map<string, string>()
      let frontier = [c]
      for (let k = 1; k <= maxDepth && frontier.length; k++) {
        const next: string[] = []
        for (const f of frontier) g.forEachNeighbor(f, (nb) => {
          if (!hop.has(nb)) { hop.set(nb, k); parent.set(nb, f); next.push(nb) }
        })
        frontier = next
      }
      g.forEachNode((n) => { if (!hop.has(n)) g.dropNode(n) })
      const angle = new Map<string, number>([[c, 0]])
      g.setNodeAttribute(c, 'x', 0); g.setNodeAttribute(c, 'y', 0); g.setNodeAttribute(c, 'size', 11)
      for (let k = 1; k <= maxDepth; k++) {
        const ring = [...hop].filter(([, h]) => h === k).map(([n]) => n)
          .sort((a, b) => angle.get(parent.get(a)!)! - angle.get(parent.get(b)!)! || a.localeCompare(b))
        ring.forEach((n, i) => {
          const t = (2 * Math.PI * i) / ring.length + k * 0.35 // offset each ring so spokes don't line up
          angle.set(n, t)
          g.setNodeAttribute(n, 'x', k * Math.cos(t)); g.setNodeAttribute(n, 'y', k * Math.sin(t))
        })
      }
    } else {
      g.forEachNode((n) => { g.setNodeAttribute(n, 'x', Math.random()); g.setNodeAttribute(n, 'y', Math.random()) })
      // ponytail: synchronous layout; move to the FA2 web worker if 10k-node vaults stutter on open
      if (g.order > 1) forceAtlas2.assign(g, { iterations: g.order > 3000 ? 60 : 200, settings: { ...forceAtlas2.inferSettings(g), barnesHutOptimize: g.order > 500 } })
    }
    return g
  }

  function draw() {
    renderer?.kill()
    renderer = null
    if (!data || !container || !webgl) return
    const g = build(data, center, depth, hubs)
    shown = g.order
    const orbit = !!center && g.hasNode(center)
    renderer = new Sigma(g, container, {
      labelFont: css('--ui'), labelSize: 14, labelWeight: '600', labelColor: { color: css('--ink') },
      defaultEdgeColor: css('--line'), labelRenderedSizeThreshold: orbit || g.order < 300 ? 0 : 7, zIndex: true,
      stagePadding: orbit ? 24 : 40,
      defaultDrawNodeHover: (ctx, n) => {
        // sigma's own hover box is white, which hides the label in dark
        ctx.font = `600 14px ${css('--ui')}`
        const w = ctx.measureText(n.label ?? '').width
        ctx.fillStyle = css('--sheet-2')
        ctx.beginPath(); ctx.roundRect(n.x - n.size - 4, n.y - 14, w + 2 * n.size + 14, 28, 8); ctx.fill()
        ctx.fillStyle = css('--ink'); ctx.fillText(n.label ?? '', n.x + n.size + 3, n.y + 5)
        ctx.fillStyle = n.color; ctx.beginPath(); ctx.arc(n.x, n.y, n.size, 0, 2 * Math.PI); ctx.fill()
      },
    })
    if (orbit) {
      // Fit whole rings, not just the nodes that happen to be on them.
      const far = Math.max(1, ...g.mapNodes((_, a) => Math.hypot(a.x, a.y)))
      renderer.setCustomBBox({ x: [-far, far], y: [-far, far] }); renderer.refresh()
    }
    // In orbit, spokes from the centre read stronger than edges between neighbours.
    if (orbit) g.forEachEdge(center!, (e) => g.setEdgeAttribute(e, 'color', css('--ink-3')))
    renderer.on('clickNode', ({ node }) => {
      if (node === center && isFile(g.getNodeAttribute(node, 'kind'))) onopen(node)
      else center = node
    })
    renderer.on('doubleClickNode', ({ node, preventSigmaDefault }) => {
      preventSigmaDefault()
      if (isFile(g.getNodeAttribute(node, 'kind'))) onopen(node)
    })
    renderer.on('afterRender', () => {
      if (!orbit || !renderer) { rings = { cx: 0, cy: 0, r: [] }; return }
      const o = renderer.graphToViewport({ x: 0, y: 0 })
      const r: number[] = []
      // Only as many rings as have something on them, or the outer ones run off screen.
      const far = Math.round(Math.max(0, ...g.mapNodes((_, a) => Math.hypot(a.x, a.y))))
      for (let k = 1; k <= Math.min(depth, far); k++) { const p = renderer.graphToViewport({ x: k, y: 0 }); r.push(Math.hypot(p.x - o.x, p.y - o.y)) }
      rings = { cx: o.x, cy: o.y, r }
    })
  }

  $effect(() => { void [data, center, depth, hubs]; draw() })
  // The bar wraps in a narrow window; the drawing area follows.
  $effect(() => { void barHeight; renderer?.resize(); renderer?.refresh() })

  // Without WebGL: the focus's neighbours (or every file) as a list.
  const list = $derived.by(() => {
    if (webgl || !data) return []
    const near = new Set((data.edges ?? []).flatMap((e) => (e.from === center ? [e.to] : e.to === center ? [e.from] : [])))
    return (data.nodes ?? []).filter((n) => (center ? near.has(n.id) : isFile(n.kind)))
  })

  async function load() { data = await api.graph() }
  onMount(() => {
    load()
    const off = api.onVaultChanged(load)
    // Canvas colours are read once, so a theme change means drawing again.
    const theme = new MutationObserver(() => draw())
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'data-look'] })
    const dark = matchMedia('(prefers-color-scheme: dark)')
    dark.addEventListener('change', draw)
    const offScale = onScale(draw)
    return () => { off(); theme.disconnect(); dark.removeEventListener('change', draw); offScale(); renderer?.kill() }
  })

  const centerLabel = $derived(data?.nodes?.find((n) => n.id === center))
</script>

<div class="graph" style="--under: {barHeight + 20}px">
  <!-- under the canvas, so a ring never crosses out a node -->
  <svg class="rings" aria-hidden="true">
    {#each rings.r as r}<circle cx={rings.cx} cy={rings.cy} {r} />{/each}
  </svg>
  <div class="canvas" bind:this={container}></div>
  {#if !webgl}
    <div class="plain">
      <p class="muted">The orbit needs WebGL, which isn't available here. {center ? 'Connected to this one:' : 'All files:'}</p>
      {#each list as n (n.id)}
        <button onclick={() => (isFile(n.kind) ? onopen(n.id) : (center = n.id))}>{n.label}</button>
      {/each}
    </div>
  {/if}
  <h2>Connections</h2>

  <div class="bar" bind:offsetHeight={barHeight}>
    {#if center && centerLabel}
      <span class="focus">{centerLabel.label}</span>
      <label>Rings <select bind:value={depth}>{#each [1, 2, 3, 4] as d}<option value={d}>{d}</option>{/each}</select></label>
      {#if isFile(centerLabel.kind)}<button class="primary" onclick={() => onopen(center!)}>Open</button>{/if}
      <button onclick={() => (center = null)}>Show everything</button>
    {:else}
      <span class="hint">{webgl ? `${shown} items. Click one to put it in orbit.` : `${list.length} files`}</span>
    {/if}
    <label class="check"><input type="checkbox" bind:checked={hubs} /> Tags, projects and sessions</label>
  </div>
  {#if data && (data.nodes ?? []).length === 0}
    <p class="empty">The orbit fills in as you and your agents add files.</p>
  {/if}
</div>

<style>
  .graph { position: absolute; inset: 0; overflow: hidden; }
  /* between the heading and the control bar, so no ring or label hides under either */
  .canvas, .rings { position: absolute; left: 0; top: 44px; width: 100%; height: calc(100% - 44px - var(--under)); }
  .rings { pointer-events: none; }
  .rings circle { fill: none; stroke: var(--chrome-2); stroke-width: 2; }
  h2 { position: absolute; left: 22px; top: 10px; margin: 0; font-size: 24px; font-weight: 700; pointer-events: none; }
  .plain { position: absolute; inset: 0; overflow-y: auto; padding: 56px 22px 130px; }
  .plain button { display: block; text-align: left; }
  .bar { position: absolute; left: 12px; right: 12px; bottom: 12px; display: flex; flex-wrap: wrap; align-items: center; gap: 4px 12px; padding: 8px 14px; background: var(--sheet-2); border-radius: 12px; font-size: 15px; }
  .bar button:not(.primary):hover { background: var(--sheet); }
  .focus { font-weight: 700; max-width: 32ch; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .hint, label { color: var(--ink-2); }
  label { display: flex; align-items: center; gap: 6px; }
  select { background: var(--sheet); border: 1.5px solid var(--line); border-radius: 7px; padding: 2px 4px; }
  .check { margin-left: auto; }
  .empty { position: absolute; top: 40%; width: 100%; text-align: center; color: var(--ink-2); }
</style>
