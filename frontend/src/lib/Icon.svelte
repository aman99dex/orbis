<script lang="ts" module>
  // Paths from docs/design/mockup.src.html; 24x24, stroked.
  const d = {
    note: 'M6 3h9l4 4v14H6zM15 3v4h4M9 12h7M9 16h5',
    page: 'M3 5h18v14H3zM3 9h18M6 7h.01M9 7h.01',
    artifact: 'M12 3l9 9-9 9-9-9zM9 12h6M12 9v6',
    pdf: 'M6 3h9l4 4v14H6zM15 3v4h4M9 17v-5h2a1.500 1.500 0 0 1 0 3H9',
    image: 'M3 5h18v14H3zM3 16l5-5 5 5 3-3 5 5M16 9h.01',
    file: 'M6 3h9l4 4v14H6zM15 3v4h4',
    folder: 'M3 6h6l2 2h10v11H3z',
    plus: 'M12 5v14M5 12h14',
    search: 'M11 5a6 6 0 1 1 0 12a6 6 0 1 1 0-12M16 16l4 4',
    updown: 'M8 9l4-4 4 4M8 15l4 4 4-4',
    upload: 'M12 16V5m-4 4 4-4 4 4M5 19h14',
    graph: 'M12 9a3 3 0 1 1 0 6a3 3 0 1 1 0-6M2 12c0-2.8 4.500-5 10-5s10 2.200 10 5-4.500 5-10 5S2 14.800 2 12',
    close: 'M6 6l12 12M18 6L6 18',
    more: 'M5 12h.01M12 12h.01M19 12h.01',
    present: 'M3 4h18v12H3zM12 16v4M8 20h8M10 8l5 2-5 2z',
    edit: 'M4 20h4L19 9l-4-4L4 16zM13.500 6.500l4 4',
    check: 'M5 13l4 4L19 7',
    undo: 'M9 7L4 12l5 5M4 12h11a5 5 0 0 0 0-10',
    chevron: 'M9 6l6 6-6 6',
    panel: 'M3 5h18v14H3zM15 5v14',
    tag: 'M4 4h8l8 8-8 8-8-8zM8.500 8.500h.01',
    task: 'M4 4h16v16H4zM8 12l3 3 5-6',
    drawing: 'M4 4h9v7H4zM16 13a4 4 0 1 1 0 8a4 4 0 1 1 0-8M13 8h4v5',
    terminal: 'M3 5h18v14H3zM7 9l3 3-3 3M12 15h5',
    run: 'M7 4l13 8-13 8z',
    chat: 'M4 5h16v11h-9l-5 4v-4H4z',
    agent: 'M12 3l2.200 6.800L21 12l-6.800 2.200L12 21l-2.200-6.800L3 12l6.800-2.200z',
    git: 'M7 8.500v7M7 3.500a2.500 2.500 0 1 1 0 5a2.500 2.500 0 1 1 0-5M7 15.500a2.500 2.500 0 1 1 0 5a2.500 2.500 0 1 1 0-5M17 5.500a2.500 2.500 0 1 1 0 5a2.500 2.500 0 1 1 0-5M17 10.500c0 4-5 3-9 5',
    split: 'M3 5h18v14H3zM12 5v14',
    settings: 'M4 7h10M18 7h2M4 17h2M10 17h10M16 5v4M8 15v4',
  }
  export type IconName = keyof typeof d
</script>

<script lang="ts">
  let { name }: { name: IconName } = $props()
</script>

<svg class="i" viewBox="0 0 24 24" aria-hidden="true" data-icon={name}><path d={d[name]} /></svg>

<style>
  .i { width: 17px; height: 17px; flex: none; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linejoin: round; stroke-linecap: round; }
  [data-icon="more"] { stroke-width: 2.8; }
</style>
