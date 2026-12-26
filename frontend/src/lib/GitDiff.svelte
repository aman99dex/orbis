<!-- One changed file: the last commit on the left, the file as it is now on the right. -->
<script lang="ts">
  import { SvelteSet } from 'svelte/reactivity'
  import { diffLines } from './changes'
  import { compare, type GitFile, type Side } from './git'
  import { endings, fold, lines, rows, seen, seenName } from './gitRows'

  /** `file` is a new object whenever the list was read again, and then the comparison is too. */
  let { file, onopen, onback }: { file: GitFile; onopen: (path: string) => void; onback?: () => void } = $props()

  const MOST = 3000
  let got = $state.raw<{ path: string; old: Side; new: Side } | null>(null)
  let error = $state('')
  const open = new SvelteSet<number>()
  let asked = 0
  $effect(() => {
    const n = ++asked, f = file
    compare(f).then((r) => { if (n === asked) { if (got?.path !== f.path) open.clear(); got = { path: f.path, ...r }; error = '' } },
      (e) => { if (n === asked) { got = null; error = String(e) } })
  })

  const cur = $derived(got?.path === file.path ? got : null)
  const readable = (s: Side) => s.kind === 'text' || s.kind === 'odd'
  const kb = (n: number) => (n < 1024 ? `${n} bytes` : n < 1 << 20 ? `${Math.round(n / 1024)} KB` : `${(n / (1 << 20)).toFixed(1)} MB`)
  const words = (s: Side) => (s.kind === 'none' ? 'no file' : kb(s.size))
  // What there is to say instead of, or above, the lines.
  const note = $derived.by(() => {
    if (!cur) return ''
    const { old: a, new: b } = cur, sizes = `Before: ${words(a)}. Now: ${words(b)}.`
    if (a.kind === 'binary' || b.kind === 'binary') return `This isn’t text, so it can’t be compared here. ${sizes}`
    if (b.kind === 'utf16') return `This file is saved as UTF-16, so it can’t be compared here. Save it as UTF-8 in a text editor. ${sizes}`
    if (a.kind === 'utf16') return `The old version was saved as UTF-16, so it can’t be compared here. ${sizes}`
    if (a.kind === 'big' || b.kind === 'big') return `This file is too big to compare here. ${sizes}`
    if (!a.text && !b.text) return 'The file is empty.'
    if (a.text === b.text) return file.kind === 'renamed' ? 'Only the name changed.' : 'The text is the same.'
    if (!differs) return endings(a.text, b.text, true)
    return a.kind === 'odd' || b.kind === 'odd' ? 'This file isn’t UTF-8 text, so some characters show as �.' : ''
  })
  const all = $derived.by(() => {
    if (!cur || !readable(cur.old) && cur.old.kind !== 'none' || !readable(cur.new) && cur.new.kind !== 'none') return []
    const a = lines(cur.old.text), b = lines(cur.new.text)
    return rows(a, b, diffLines(a, b))
  })
  const differs = $derived(all.some((r) => !r.same))
  const extra = $derived([
    cur && differs && cur.old.text && cur.new.text ? endings(cur.old.text, cur.new.text, false) : '',
    file.mode ? `${file.mode}.` : '',
  ].filter(Boolean).join(' '))
  const parts = $derived(fold(all.slice(0, MOST)))
  const hidden = $derived(file.path.split('/').some((p) => p.startsWith('.') || p === 'node_modules' || p === '__pycache__'))
</script>

<section class="diff" aria-label="Changes in {seenName(file.path)}">
  <header>
    {#if onback}<button class="line" onclick={onback}>Back to the list</button>{/if}
    <h3>{file.from ? `${seenName(file.from, file.path)} → ${seenName(file.path, file.from)}` : seenName(file.path)}</h3>
    {#if file.kind !== 'removed' && !hidden && !file.path.endsWith('/')}<button class="line" onclick={() => onopen(file.path)}>Open file</button>{/if}
  </header>
  {#if file.why}<p>{file.why}.</p>{/if}
  {#if error}<p class="bad" role="alert">{error}</p>{/if}
  {#if note}<p>{note}</p>{/if}
  {#if extra}<p class="extra">{extra}</p>{/if}
  {#if differs}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (so that the keyboard can scroll it) -->
    <div class="scroll" tabindex="0" role="region" aria-label="Before and now, side by side">
      <table>
        <colgroup><col class="num" /><col /><col class="num" /><col /></colgroup>
        <thead><tr><th colspan="2">{file.kind === 'new' ? 'Not in Git yet' : 'Last commit'}</th><th colspan="2">{file.kind === 'removed' ? 'Removed' : 'Now'}</th></tr></thead>
        {#each parts as p, i (i)}
          <tbody>
            {#if p.hidden && !open.has(i)}
              <tr class="gap"><td colspan="4"><button onclick={() => open.add(i)}>Show {p.rows.length} unchanged lines</button></td></tr>
            {:else}
              {#each p.rows as r}
                <tr>
                  <td class="n">{r.a ?? ''}</td><td class={{ gone: !r.same && r.a, none: !r.a }}>{r.a && r.b && !r.same ? seen(r.old, r.now) : seen(r.old)}</td>
                  <td class="n">{r.b ?? ''}</td><td class={{ added: !r.same && r.b, none: !r.b }}>{r.a && r.b && !r.same ? seen(r.now, r.old) : seen(r.now)}</td>
                </tr>
              {/each}
            {/if}
          </tbody>
        {/each}
      </table>
      {#if all.length > MOST}<p>Only the first {MOST.toLocaleString('en')} lines are shown.</p>{/if}
    </div>
  {/if}
</section>

<style>
  .diff { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  header { display: flex; flex: none; align-items: center; gap: 8px; min-height: 36px; margin-bottom: 4px; }
  h3 { flex: 1; min-width: 0; margin: 0; font-size: 16px; font-weight: 600; overflow-wrap: anywhere; }
  .line { flex: none; padding: 4px 10px; border: 1.5px solid var(--line); }
  p { margin: 4px 0 8px; color: var(--ink-2); overflow-wrap: anywhere; }
  .bad { color: var(--danger); white-space: pre-wrap; }
  .scroll { flex: 0 1 auto; min-height: 0; overflow-y: auto; border: 1.5px solid var(--line); border-radius: 8px; }
  .scroll:focus-visible { outline-offset: -2px; }
  .scroll p { padding: 0 10px; }
  table { width: 100%; table-layout: fixed; border-collapse: collapse; font: 13px/1.55 var(--mono); }
  thead th { position: sticky; top: 0; z-index: 1; padding: 4px 10px; background: var(--sheet-2); color: var(--ink-2); font: 700 14px/1.4 var(--ui); text-align: left; }
  .num { width: 44px; }
  td { padding: 0 8px; vertical-align: top; white-space: pre-wrap; overflow-wrap: anywhere; tab-size: 4; }
  .n { padding: 0 4px; color: var(--ink-3); text-align: right; user-select: none; white-space: nowrap; overflow-wrap: normal; }
  td:nth-child(3) { border-left: 1.5px solid var(--line); }
  .none { background: var(--sheet-2); }
  /* The sign is there for those who don't see the colours apart. */
  .gone, .added { position: relative; padding-left: 20px; }
  .gone { background: color-mix(in srgb, var(--danger) 14%, transparent); }
  .added { background: color-mix(in srgb, var(--code-text) 16%, transparent); }
  .gone::before, .added::before { position: absolute; left: 7px; }
  .gone::before { content: '−'; content: '−' / 'removed: '; color: var(--danger); }
  .added::before { content: '+'; content: '+' / 'added: '; color: var(--code-text); }
  .gap td { padding: 0; }
  .gap button { width: 100%; border-radius: 0; padding: 3px 10px; background: var(--sheet-2); color: var(--ink-2); font: 600 14px/1.4 var(--ui); text-align: left; }
  .gap button:focus-visible { outline-offset: -2px; }
</style>
