<script lang="ts">
  import { tick, untrack } from 'svelte'
  import type { Card, FolderInfo } from './api'
  import Icon from './Icon.svelte'
  import { menu } from './menu'
  import { buildTree, flatten, moved as renamed, parentOf, within, type Row, type Sort } from './tree'
  import { fileManager, modKey } from './platform'
  import { LOOKS } from './scene'
  import { templates } from './notes'
  import { here as inGit, lookHere } from './git'

  let { cards, folders, changed, current, info, theme, look, onlook, memory, onopen, onnew, onnewfolder, onnewfile, onimport, onrename, ontrash, onreveal, onview, blockExternal, onblock, capture, captureNote, oncapture, onpalette, onfolder, pins, onpin, onbeside, onmove, onrenamefolder, ontrashfolder, onduplicate, ontheme, ontoday, onfromtemplate, onexportfile, onsize, onexport, onimportzip, onmemory, onconnect, onbring, onpane, onterminal }: {
    cards: Card[]; folders: string[]; changed: Set<string>; current: string | null
    info: FolderInfo | null; theme: string; look: string; memory: boolean
    onlook: (l: string) => void
    onopen: (path: string, newTab?: boolean) => void
    onnew: (kind: string, folder: string | null) => void
    onnewfolder: (path: string) => void
    onnewfile: (path: string) => void
    onimport: () => void
    onrename: (path: string, name: string) => void
    ontrash: (path: string) => void
    onreveal: (path: string | null) => void
    onview: (kind: 'table' | 'board' | 'calendar', folder?: string) => void
    ontoday: () => void; onfromtemplate: (path: string) => void
    onexportfile: (path: string, kind: 'pdf' | 'slides' | 'html') => void
    onsize: (step: number) => void
    blockExternal: boolean; onblock: () => void
    capture: string; captureNote: string; oncapture: (shortcut: string) => void
    onpalette: () => void
    pins: string[]; onpin: (path: string) => void
    onbeside: (path: string) => void
    onmove: (path: string, folder: string, isFolder: boolean) => void
    onrenamefolder: (path: string, name: string) => void
    ontrashfolder: (path: string) => void
    onduplicate: (path: string) => void
    onfolder: (path: string | null) => void
    ontheme: (t: string) => void
    onexport: () => void; onimportzip: () => void; onmemory: () => void; onconnect: () => void; onbring: () => void
    onterminal: () => void
    onpane: (pane: 'find' | 'tags' | 'tasks' | 'git') => void
  } = $props()

  const ROW = 32
  const uid = (key: string) => 'row-' + key.replace(/\s/g, '_')

  // Git is offered only in a folder that has it. Looking for that runs nothing.
  $effect(() => { if (info?.root) lookHere() })

  // Which folders are closed, remembered per vault.
  let closed = $state(new Set<string>())
  let loadedFor = ''
  $effect(() => {
    const r = info?.root
    if (!r || r === loadedFor) return
    loadedFor = r
    try { closed = new Set(JSON.parse(localStorage.getItem(`orbis-closed:${r}`) || '[]')) } catch { closed = new Set() }
    try { sort = (localStorage.getItem(`orbis-sort:${r}`) as Sort) || 'name' } catch { sort = 'name' }
  })
  let sort = $state<Sort>('name')
  function sortBy(s: Sort) {
    sort = s
    try { localStorage.setItem(`orbis-sort:${loadedFor}`, s) } catch {}
  }
  function toggle(path: string, open = closed.has(path)) {
    const next = new Set(closed)
    if (open) next.delete(path)
    else next.add(path)
    closed = next
    try { localStorage.setItem(`orbis-closed:${loadedFor}`, JSON.stringify([...next])) } catch {}
  }

  const nodes = $derived(buildTree(cards, folders))
  const rows = $derived(flatten(nodes, closed, sort, pins))

  let sel = $state('')
  let renaming = $state('') // the key of the row being renamed
  let adding = $state<string | null>(null) // parent folder of the folder being named
  let addingFile = $state(false) // it is a file that is being named
  let draft = $state('')

  // The inline "new folder" box is one more row, right under its parent.
  const shown = $derived.by(() => {
    if (adding === null) return rows
    const at = adding ? rows.findIndex((r) => r.key === 'd:' + adding) : rows.findLastIndex((r) => r.pin)
    const depth = adding && at >= 0 ? rows[at].depth + 1 : 0
    const row: Row = { key: 'new', path: '', name: '', depth, folder: !addingFile, open: false }
    return [...rows.slice(0, at + 1), row, ...rows.slice(at + 1)]
  })

  let tree = $state<HTMLDivElement>()
  let top = $state(0)
  let height = $state(600)
  const first = $derived(Math.max(0, Math.min(Math.floor(top / ROW), shown.length - 1) - 10))
  const windowed = $derived(shown.slice(first, first + Math.ceil(height / ROW) + 20))

  function reveal(key: string) {
    const i = shown.findIndex((r) => r.key === key)
    if (!tree || i < 0) return
    if (i * ROW < tree.scrollTop) tree.scrollTop = i * ROW
    else if ((i + 1) * ROW > tree.scrollTop + tree.clientHeight) tree.scrollTop = (i + 1) * ROW - tree.clientHeight
  }

  // Follow the open document: open its folders and bring it into view. Only when it changes,
  // so a refresh never moves the list.
  let followed: string | null = null
  $effect(() => {
    const p = current
    if (!p || p === followed || !cards.some((c) => c.path === p)) return
    followed = p
    untrack(() => {
      if (sel === 'p:' + p) return // picked from Pinned: stay there
      for (let d = parentOf(p); d; d = parentOf(d)) if (closed.has(d)) toggle(d, true)
      sel = 'f:' + p
      tick().then(() => reveal('f:' + p))
    })
  })
  $effect(() => { if (!current) followed = null })

  /** Where a new item goes: the folder selected in the tree, else the default place. */
  export function folderForNew(): string | null {
    return sel.startsWith('d:') && nodes.has(sel.slice(2)) ? sel.slice(2) : null
  }

  export function newFolder(parent: string | null = folderForNew(), file = false) {
    addingFile = file
    if (parent) toggle(parent, true)
    draft = ''
    adding = parent ?? ''
    tick().then(() => reveal('new'))
  }

  function startRename(r: Row) {
    if (r.key === 'pins') return
    sel = r.key
    draft = r.folder ? r.path.slice(r.path.lastIndexOf('/') + 1) : r.name
    before = draft
    renaming = r.key
  }

  /** Closed folders and the selection follow a rename or move. */
  export function moved(from: string, to: string) {
    closed = new Set([...closed].map((p) => renamed(p, from, to)))
    try { localStorage.setItem(`orbis-closed:${loadedFor}`, JSON.stringify([...closed])) } catch {}
    const [kind, path] = [sel.slice(0, 2), sel.slice(2)]
    if (path) sel = kind + renamed(path, from, to)
  }
  function pin(r: Row) {
    onpin(r.path)
    sel = 'f:' + r.path // its row under Pinned comes or goes
  }

  let cancelled = false
  let before = '' // what the rename box held at first: a title may hold characters a file name can't
  function commit() {
    const name = draft.trim(), from = renaming, parent = adding
    renaming = ''
    adding = null
    if (cancelled || !name || (from && name === before.trim())) { cancelled = false; return }
    if (from.startsWith('d:')) onrenamefolder(from.slice(2), name)
    else if (from) onrename(from.slice(2), name)
    else if (parent !== null) {
      const clean = name.replace(/[\\/:*?"<>|]/g, ' ').trim().replace(/^\.+/, '')
      if (!clean) return
      const path = parent ? `${parent}/${clean}` : clean
      if (addingFile) { onnewfile(path); return }
      sel = 'd:' + path
      onnewfolder(path)
    }
  }
  function inputKeys(e: KeyboardEvent) {
    e.stopPropagation()
    if (e.key !== 'Enter' && e.key !== 'Escape') return
    e.preventDefault()
    cancelled = e.key === 'Escape'
    commit()
    tree?.focus()
  }
  // After a tick: the bound value isn't in the box yet when the action runs, so there'd be nothing to select.
  const focusInput = (el: HTMLInputElement) => { tick().then(() => { el.focus()
    // A name with its ending in view: typing replaces the name and keeps the ending.
    const dot = el.value.lastIndexOf('.')
    if (dot > 0 && rows.some((r) => r.key === renaming && !r.folder && r.path.endsWith(el.value))) el.setSelectionRange(0, dot)
    else el.select()
  }) }

  type Menu = 'new' | 'dir' | 'settings' | 'row' | 'move' | ''
  let open = $state<Menu>('')
  let target = $state<Row | null>(null)
  let at = $state({ x: 0, y: 0 })
  const show = (m: Menu) => (open = open === m ? '' : m)
  const close = () => (open = '')
  const pick = (fn: () => void) => () => { open = ''; fn() }

  function rowMenu(r: Row, x: number, y: number) {
    if (r.key === 'pins' || r.key === 'new') return
    sel = r.key
    target = r
    at = { x: Math.min(x, innerWidth - 232), y: Math.max(8, Math.min(y, innerHeight - (r.folder ? 325 : r.card?.type === 'note' ? 481 : 371))) }
    tree?.focus()
    open = 'row'
  }

  /** Whether dropping `r` into `folder` ('' is the top) would move it. */
  const canMove = (r: Row, folder: string) => folder !== parentOf(r.path) && !(r.folder && within(folder, r.path))
  const targets = (r: Row) => [...nodes.keys()].filter((f) => canMove(r, f)).sort((a, b) => a.localeCompare(b))

  // Drag to move, with pointer events: the window's own file drop stops HTML5 drag and drop on Windows.
  let drag = $state<{ row: Row; x: number; y: number; over: string | null } | null>(null)
  function press(e: PointerEvent, r: Row) {
    if (e.button !== 0 || e.pointerType === 'touch' || r.key === 'new' || r.key === 'pins' || (e.target as HTMLElement).closest('button, input')) return
    const x0 = e.clientX, y0 = e.clientY
    let x = x0, y = y0, started = false, cancelled = false, frame = 0
    const aim = () => {
      const hit = document.elementFromPoint(x, y)
      let over: string | null = null
      if (hit && tree!.contains(hit)) {
        const key = hit.closest('.row')?.id
        const t = key ? shown.find((s) => uid(s.key) === key) : undefined
        // Empty space, and the top folder's own files, stand for the top folder.
        const folder = !t ? '' : t.pin ? null : t.folder ? t.path : t.depth === 0 ? '' : null
        if (folder !== null && canMove(r, folder)) over = folder
      }
      drag = { row: r, x, y, over }
    }
    const scroll = () => {
      const b = tree!.getBoundingClientRect()
      const by = x < b.left || x > b.right ? 0 : y < b.top + 32 ? -10 : y > b.bottom - 32 ? 10 : 0
      if (by) { const was = tree!.scrollTop; tree!.scrollTop += by; if (tree!.scrollTop !== was) aim() }
      frame = requestAnimationFrame(scroll)
    }
    const move = (ev: PointerEvent) => {
      x = ev.clientX; y = ev.clientY
      if (cancelled || (!started && Math.hypot(x - x0, y - y0) < 6)) return
      if (!started) { started = true; document.body.style.userSelect = 'none'; frame = requestAnimationFrame(scroll) }
      getSelection()?.removeAllRanges()
      aim()
    }
    const stop = () => { cancelled = true; drag = null; cancelAnimationFrame(frame); document.body.style.userSelect = '' }
    const end = (ev: Event) => {
      const over = ev.type === 'pointerup' ? drag?.over : null
      stop()
      window.removeEventListener('pointermove', move)
      window.removeEventListener('pointerup', end)
      window.removeEventListener('pointercancel', end)
      window.removeEventListener('keydown', escape, true)
      if (!started) return
      // The release of a drag is not a click on whatever is under it.
      const swallow = (c: Event) => { c.stopPropagation(); c.preventDefault() }
      window.addEventListener('click', swallow, true)
      setTimeout(() => window.removeEventListener('click', swallow, true))
      if (over !== null && over !== undefined) onmove(r.path, over, r.folder)
    }
    const escape = (ev: KeyboardEvent) => {
      if (ev.key !== 'Escape' || !started) return
      ev.preventDefault(); ev.stopPropagation()
      stop()
    }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', end)
    window.addEventListener('pointercancel', end)
    window.addEventListener('keydown', escape, true)
  }

  function click(e: MouseEvent, r: Row) {
    sel = r.key
    tree?.focus()
    if (r.folder) toggle(r.path)
    else onopen(r.path, e.ctrlKey || e.metaKey)
  }

  function keys(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey) return
    const i = rows.findIndex((r) => r.key === sel), r = rows[i]
    const go = (n: number) => {
      const next = rows[Math.max(0, Math.min(n, rows.length - 1))]
      if (next) { sel = next.key; reveal(sel) }
    }
    const page = Math.max(1, Math.floor(height / ROW) - 1)
    if (e.key === 'ArrowDown') go(i + 1)
    else if (e.key === 'ArrowUp') go(i < 0 ? 0 : i - 1)
    else if (e.key === 'Home') go(0)
    else if (e.key === 'End') go(rows.length - 1)
    else if (e.key === 'PageDown') go(i + page)
    else if (e.key === 'PageUp') go(i - page)
    else if (!r) return
    else if (e.key === 'ArrowRight') { if (r.folder && !r.open) toggle(r.path); else if (r.folder) go(i + 1) }
    else if (e.key === 'ArrowLeft') {
      if (r.folder && r.open) toggle(r.path)
      else if (r.pin) { if (!r.folder) go(rows.findIndex((x) => x.key === 'pins')) }
      else { const p = parentOf(r.path); if (p) go(rows.findIndex((x) => x.key === 'd:' + p)) }
    }
    else if (e.key === 'Enter' || e.key === ' ') { if (r.folder) toggle(r.path); else onopen(r.path) }
    else if (e.key === 'F2') startRename(r)
    else if (e.key === 'Delete') { if (!r.folder) ontrash(r.path) }
    else if (e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) {
      const box = document.getElementById(uid(r.key))?.getBoundingClientRect()
      if (box) rowMenu(r, box.left + 24, box.bottom)
    }
    else return
    e.preventDefault()
  }
</script>

<aside class="side" aria-label="Files">
  <div class="start">
    <button class="find" onclick={onpalette} title="Search files and commands ({modKey}+K)"><Icon name="search" /><span>Search</span><kbd>{modKey} K</kbd></button>
    <button class="new" aria-haspopup="menu" aria-expanded={open === 'new'} title="New note, code file, drawing…" onclick={() => show('new')}><Icon name="plus" /><span>New</span></button>
  </div>
  {#if open === 'new'}
    <div class="menu" role="menu" aria-label="New" style="top:46px" use:menu={close}>
      <button role="menuitem" onclick={pick(() => onnew('note', folderForNew()))}><Icon name="note" />Note</button>
      <button role="menuitem" onclick={pick(() => onnew('drawing', folderForNew()))}><Icon name="drawing" />Drawing</button>
      <button role="menuitem" onclick={pick(() => onnew('page', folderForNew()))}><Icon name="page" />HTML page</button>
      <button role="menuitem" onclick={pick(() => newFolder(undefined, true))}><Icon name="file" />Code file</button>
      <button role="menuitem" onclick={pick(() => newFolder())}><Icon name="folder" />Folder</button>
      <hr />
      <button role="menuitem" onclick={pick(ontoday)}><Icon name="note" />Today’s note</button>
      {#each [['table', 'Table'], ['board', 'Board'], ['calendar', 'Calendar']] as const as [kind, label] (kind)}
        <button role="menuitem" onclick={pick(() => onview(kind, folderForNew() ?? ''))}><Icon name="file" />{label}</button>
      {/each}
      {#each templates(cards) as t (t.path)}
        <button role="menuitem" onclick={pick(() => onfromtemplate(t.path))}><Icon name="note" />From template: {t.path.slice('templates/'.length, -3)}</button>
      {/each}
      <hr />
      <button role="menuitem" onclick={pick(onimport)}><Icon name="upload" />Add files from this computer</button>
    </div>
  {/if}
  <div class="panes">
    <button onclick={() => onpane('find')} title="Find in all files ({modKey}+Shift+F)"><Icon name="search" />Find</button>
    <button onclick={() => onpane('tags')}><Icon name="tag" />Tags</button>
    <button onclick={() => onpane('tasks')}><Icon name="task" />Tasks</button>
    {#if $inGit}<button class="only" aria-label="Git changes" title="Git changes" onclick={() => onpane('git')}><Icon name="git" /></button>{/if}
  </div>

  <div class="tree" class:droproot={drag?.over === ''} role="tree" tabindex="0" aria-label="Files and folders" aria-activedescendant={sel ? uid(sel) : undefined}
    bind:this={tree} bind:clientHeight={height} onscroll={() => (top = tree!.scrollTop)} onkeydown={keys}>
    <div role="none" style="height:{(shown.length + (drag ? 1 : 0)) * ROW}px; position:relative">
      <div role="none" style="position:absolute; left:0; right:0; top:{first * ROW}px">
        {#each windowed as r, i (r.key)}
          {@const section = r.folder && r.depth === 0 && r.key !== 'new'}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div class="row" class:sec={section} class:on={!r.folder && r.path === current} class:sel={r.key === sel}
            class:drop={!!drag && r.folder && !r.pin && drag.over === r.path} class:after={!r.pin && !!shown[first + i - 1]?.pin}
            onpointerdown={(e) => press(e, r)}
            id={uid(r.key)} role="treeitem" tabindex="-1" aria-level={r.depth + 1} aria-selected={r.key === sel}
            aria-expanded={r.folder ? r.open : undefined} title={r.card ? `${r.name}\n${r.card.summary || r.path}` : r.path}
            style="padding-left:{8 + Math.max(0, r.depth - 1) * 22 + (r.folder && r.depth ? 0 : r.depth > 1 ? 4 : 0)}px"
            onclick={(e) => r.key !== 'new' && click(e, r)}
            onauxclick={(e) => { if (e.button === 1 && !r.folder) { e.preventDefault(); onopen(r.path, true) } }}
            onmousedown={(e) => { if (e.button < 2 && !(e.target as HTMLElement).closest('input')) e.preventDefault() }}
            oncontextmenu={(e) => { e.preventDefault(); if (r.key !== 'new') rowMenu(r, e.clientX, e.clientY) }}>
            {#if !section}<Icon name={r.folder ? 'folder' : ((r.card?.type as any) || 'file')} />{/if}
            {#if r.key === 'new' || r.key === renaming}
              <input use:focusInput bind:value={draft} aria-label={r.key !== 'new' ? 'New name' : addingFile ? 'File name' : 'Folder name'} placeholder={r.key === 'new' && addingFile ? 'main.py' : ''}
                onkeydown={inputKeys} onblur={() => (renaming || adding !== null) && commit()} onclick={(e) => e.stopPropagation()} />
            {:else}
              <span class="name">{r.name}</span>
              {#if r.folder}<span class="chev" class:open={r.open}><Icon name="chevron" /></span>{/if}
              <span class="end">
                {#if changed.has(r.path)}<i class="a" title="Changed by an agent"></i><span class="sr">Changed by an agent</span>{/if}
                <button class="more" tabindex="-1" aria-label="More actions for {r.name}"
                  onclick={(e) => { e.stopPropagation(); const b = e.currentTarget.getBoundingClientRect(); rowMenu(r, b.left, b.bottom) }}><Icon name="more" /></button>
              </span>
            {/if}
          </div>
        {/each}
      </div>
    </div>
  </div>

  <div class="foot">
    <button class="folder" aria-haspopup="menu" aria-expanded={open === 'dir'} onclick={() => show('dir')} title={info?.root}>
      <Icon name="folder" /><span>{info?.name ?? 'Orbis'}<small>{info?.root ?? ''}</small></span><Icon name="updown" />
    </button>
    <button class="shell" aria-label="Terminal" title="Terminal (Ctrl `)" onclick={onterminal}><Icon name="terminal" /></button>
    <button class="gear" aria-label="Settings" aria-haspopup="menu" aria-expanded={open === 'settings'} title="Settings" onclick={() => show('settings')}><Icon name="settings" /></button>
  </div>
  {#if open === 'dir'}
    <div class="menu" role="menu" aria-label="Folders" style="bottom:62px" use:menu={close}>
      <button role="menuitemradio" aria-checked="true" class="cur" onclick={close}><Icon name="folder" /><span class="name">{info?.name}</span><Icon name="check" /></button>
      {#each info?.recent ?? [] as f (f.path)}
        <button role="menuitemradio" aria-checked="false" title={f.path} onclick={pick(() => onfolder(f.path))}><Icon name="folder" /><span class="name">{f.name}</span></button>
      {/each}
      <hr />
      <button role="menuitem" onclick={pick(() => onfolder(null))}><Icon name="plus" />Open another folder</button>
      <button role="menuitem" onclick={pick(() => onreveal(null))}><Icon name="upload" />Show in {fileManager}</button>
    </div>
  {/if}
  {#if open === 'settings'}
    <div class="menu" role="menu" aria-label="Settings" style="bottom:62px; right:auto; width:290px" use:menu={close}>
      <p>Style</p>
      <!-- These stay open, so the styles can be tried one after another. -->
      <div class="looks" role="none">
        {#each LOOKS as [v, label, dot, back] (v)}
          <button role="menuitemradio" aria-checked={look === v} onclick={() => onlook(v)}><i style="background:{back}"><b style="background:{dot}"></b></i>{label}</button>
        {/each}
      </div>
      <div class="sizes" role="none">
        {#each [['', 'System'], ['light', 'Light'], ['dark', 'Dark']] as [v, label] (v)}
          <button role="menuitemradio" aria-checked={theme === v} onclick={() => ontheme(v)}>{label}</button>
        {/each}
      </div>
      <hr />
      <p>Text size</p>
      <div class="sizes" role="none">
        {#each [[0.1, 'Larger'], [-0.1, 'Smaller'], [0, 'Normal']] as const as [step, label] (label)}
          <button role="menuitem" onclick={pick(() => onsize(step))}>{label}</button>
        {/each}
      </div>
      <hr />
      <p>Sort files by</p>
      {#each [['name', 'Name'], ['new', 'Last changed, newest first'], ['old', 'Last changed, oldest first']] as [v, label] (v)}
        <button role="menuitemradio" aria-checked={sort === v} onclick={pick(() => sortBy(v as Sort))}><span class="tick">{#if sort === v}<Icon name="check" />{/if}</span>{label}</button>
      {/each}
      <hr />
      <p>Quick capture</p>
      {#each [['CommandOrControl+Shift+Space', `${modKey} Shift Space`], ['CommandOrControl+Alt+Space', `${modKey} Alt Space`], ['Alt+Shift+N', 'Alt Shift N'], ['off', 'Off']] as [v, label] (v)}
        <button role="menuitemradio" aria-checked={capture === v} onclick={pick(() => oncapture(v))}><span class="tick">{#if capture === v}<Icon name="check" />{/if}</span>{label}</button>
      {/each}
      {#if captureNote}<p class="why">{captureNote}</p>{/if}
      <hr />
      <button role="menuitemcheckbox" aria-checked={blockExternal} onclick={pick(onblock)}><span class="tick">{#if blockExternal}<Icon name="check" />{/if}</span>Block external loads in HTML pages</button>
      <button role="menuitem" onclick={pick(onconnect)}><span class="tick"></span>Connect an agent</button>
      {#if memory}<button role="menuitem" onclick={pick(onmemory)}><span class="tick"></span>Memory</button>{/if}
      <button role="menuitem" onclick={pick(onbring)}><span class="tick"></span>Bring notes in</button>
      <button role="menuitem" onclick={pick(onexport)}><span class="tick"></span>Export everything as a zip</button>
      <button role="menuitem" onclick={pick(onimportzip)}><span class="tick"></span>Import a zip</button>
    </div>
  {/if}
  {#if drag}<div class="ghost" aria-hidden="true" style="left:{drag.x + 12}px; top:{drag.y + 8}px">{drag.row.name}</div>{/if}
  {#if open === 'move' && target}
    {@const t = target}
    <div class="menu float" role="menu" aria-label="Move {t.name} to" style="left:{at.x}px; top:{Math.max(8, Math.min(at.y, innerHeight - 368))}px; max-height:360px" use:menu={close}>
      <p>Move to</p>
      {#each targets(t) as f (f)}
        <button role="menuitem" onclick={pick(() => onmove(t.path, f, t.folder))}><Icon name="folder" /><span class="name">{f || 'Top folder'}</span></button>
      {:else}
        <button role="menuitem" onclick={close}>No other folder</button>
      {/each}
    </div>
  {/if}
  {#if open === 'row' && target}
    {@const t = target}
    <div class="menu float" role="menu" aria-label="Actions for {t.name}" style="left:{at.x}px; top:{at.y}px" use:menu={close}>
      <button role="menuitem" onclick={pick(() => startRename(t))}><Icon name="edit" />Rename</button>
      {#if !t.folder}<button role="menuitem" onclick={pick(() => onbeside(t.path))}><Icon name="split" />Open to the side</button>{/if}
      {#if !t.folder}<button role="menuitem" onclick={pick(() => pin(t))}><Icon name="tag" />{pins.includes(t.path) ? 'Unpin' : 'Pin'}</button>{/if}
      <button role="menuitem" onclick={pick(() => { tree?.focus(); open = 'move' })}><Icon name="folder" />Move to…</button>
      {#if !t.folder && !['pdf', 'image'].includes(t.card?.type ?? '')}<button role="menuitem" onclick={pick(() => onduplicate(t.path))}><Icon name="file" />Duplicate</button>{/if}
      <button role="menuitem" onclick={pick(() => onnew('note', t.folder ? t.path : parentOf(t.path)))}><Icon name="note" />New note here</button>
      <button role="menuitem" onclick={pick(() => newFolder(t.folder ? t.path : parentOf(t.path), true))}><Icon name="file" />New code file here</button>
      <button role="menuitem" onclick={pick(() => newFolder(t.folder ? t.path : parentOf(t.path)))}><Icon name="folder" />New folder here</button>
      {#if t.folder}
        <button role="menuitem" onclick={pick(() => onview('table', t.path))}><Icon name="file" />Table view</button>
        <button role="menuitem" onclick={pick(() => onview('board', t.path))}><Icon name="file" />Board view</button>
      {/if}
      <button role="menuitem" onclick={pick(() => onreveal(t.path))}><Icon name="upload" />Show in {fileManager}</button>
      {#if t.card?.type === 'note'}
        <hr />
        {#each [['pdf', 'Export as PDF'], ['slides', 'Export slides as PDF'], ['html', 'Export as HTML']] as const as [kind, label] (kind)}
          <button role="menuitem" onclick={pick(() => onexportfile(t.path, kind))}><Icon name="file" />{label}</button>
        {/each}
      {/if}
      <hr />
      <button role="menuitem" onclick={pick(() => (t.folder ? ontrashfolder(t.path) : ontrash(t.path)))}><Icon name="close" />Move to recycle bin</button>
    </div>
  {/if}
</aside>

<style>
  .side { display: flex; flex-direction: column; min-height: 0; padding: 4px 10px 10px; position: relative; }
  .start { display: flex; flex: none; gap: 6px; margin-bottom: 8px; }
  .new { display: flex; flex: none; align-items: center; justify-content: center; gap: 5px; height: 34px; padding: 0 12px 0 9px; border-radius: 8px; background: var(--btn); color: var(--btn-ink); font-weight: 600; }
  .new:hover { background: var(--btn); }
  .find { display: flex; flex: 1; align-items: center; gap: 8px; min-width: 0; height: 34px; padding: 0 9px; border: 1px solid var(--line); border-radius: 8px; background: var(--sheet); color: var(--ink-2); text-align: left; }
  .find:hover { border-color: var(--soft); background: var(--sheet); color: var(--ink); }
  .find span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  @media (max-width: 900px) { .find kbd { display: none; } }
  .panes { display: flex; flex: none; gap: 4px; margin-bottom: 8px; }
  .panes button { display: flex; flex: 1; align-items: center; justify-content: center; gap: 5px; padding: 4px; font-size: 14.5px; color: var(--ink-2); }
  .panes .only { flex: none; width: 30px; }
  .panes:has(.only) { gap: 0; }
  @media (max-width: 900px) { .panes:has(.only) button:not(.only) :global(.i) { display: none; } }
  .panes button:hover { background: var(--chrome-3); color: var(--ink); }
  .tree { flex: 1; min-height: 0; overflow-y: auto; margin: 0 -4px; padding: 0 4px; scrollbar-width: thin; overflow-anchor: none; }
  .tree:focus-visible { outline-offset: -2px; border-radius: 8px; }
  .tree:focus-visible:has(.row.sel) { outline: none; } /* the row shows where the keys are */
  .row { display: flex; align-items: center; gap: 9px; width: 100%; height: 32px; padding-right: 4px; border-radius: 8px; font-size: 15.5px; cursor: pointer; user-select: none; }
  .row:hover { background: var(--chrome-3); }
  .row.on { background: var(--chrome-2); font-weight: 600; }
  .tree:focus-visible .row.sel { box-shadow: inset 0 0 0 2px var(--agent); }
  .row.sel:not(.on) { background: var(--chrome-3); }
  .row.sec { font-size: 14px; font-weight: 600; color: var(--ink-2); align-items: flex-end; padding-bottom: 4px; gap: 4px; height: 32px; }
  .row.drop, .row.drop:hover { background: var(--sheet-2); box-shadow: inset 0 0 0 2px var(--agent); }
  .row.after { background-image: linear-gradient(var(--line), var(--line)); background-size: 100% 1px; background-repeat: no-repeat; }
  .tree.droproot { box-shadow: inset 0 0 0 2px var(--agent); border-radius: 8px; }
  .ghost { position: fixed; z-index: 30; max-width: 220px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding: 3px 10px; border-radius: 8px; background: var(--sheet); box-shadow: 0 6px 20px #17122b4d; font-size: 14px; pointer-events: none; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .chev { display: flex; opacity: .6; }
  .chev :global(.i) { width: 13px; height: 13px; }
  .chev.open { transform: rotate(90deg); }
  .sec .chev { margin-bottom: 3px; }
  .end { margin-left: auto; display: flex; align-items: center; gap: 4px; }
  .a { width: 8px; height: 8px; border-radius: 50%; background: var(--agent); flex: none; margin-right: 4px; }
  .more { display: none; padding: 2px 4px; border-radius: 6px; color: var(--ink-2); }
  .row:hover .more, .row.sel .more { display: flex; }
  .more:hover { background: var(--sheet-2); }
  .row input { height: 26px; padding: 2px 6px; font-weight: 500; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .foot { display: flex; flex: none; gap: 4px; margin-top: 8px; }
  .folder { display: flex; flex: 1; min-width: 0; align-items: center; gap: 9px; padding: 9px 10px; border-radius: 10px; background: var(--chrome-3); text-align: left; font-size: 15px; line-height: 1.2; }
  .folder:hover, .gear:hover, .shell:hover { background: var(--sheet); }
  .folder span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .folder small { display: block; font-size: 13px; font-weight: 500; color: var(--ink-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .gear, .shell { flex: none; display: grid; place-items: center; width: 38px; padding: 0; border-radius: 10px; background: var(--chrome-3); }
  .menu { position: absolute; z-index: 20; left: 10px; right: 10px; background: var(--sheet); border-radius: 12px; padding: 6px; box-shadow: 0 10px 32px #17122b4d; max-height: calc(100vh - 120px); overflow-y: auto; }
  .menu.float { position: fixed; right: auto; width: 224px; }
  .menu button { display: flex; align-items: center; gap: 9px; width: 100%; min-height: 32px; padding: 2px 8px; border-radius: 8px; text-align: left; font-size: 15.5px; font-weight: 500; line-height: 1.2; }
  .menu button:hover, .menu button:focus-visible { background: var(--sheet-2); }
  .menu button:focus-visible { outline-offset: -2px; }
  .menu .cur { font-weight: 600; }
  .menu .cur :global(.i:last-child) { margin-left: auto; }
  .menu p { margin: 4px 8px; font-size: 14px; font-weight: 600; color: var(--ink-2); }
  .menu p.why { font-weight: 500; }
  .menu hr { border: 0; border-top: 1px solid var(--line); margin: 6px 4px; }
  .tick { display: flex; width: 17px; }
  .menu .sizes, .menu .looks { display: flex; gap: 4px; }
  .menu .looks button { flex-direction: column; gap: 5px; padding: 6px 2px; font-size: 13.5px; }
  .menu .looks i { display: grid; place-items: center; width: 100%; height: 34px; border: 1px solid var(--line); border-radius: 7px; }
  .menu .looks b { width: 14px; height: 14px; border-radius: 50%; }
  .menu :is(.sizes, .looks) [aria-checked="true"] { background: var(--sheet-2); font-weight: 600; box-shadow: inset 0 0 0 1.5px var(--agent); }
  .menu .sizes button { justify-content: center; padding: 2px 4px; }
</style>
