<script lang="ts">
  import { onMount, tick } from 'svelte'
  import * as api from './api'
  import * as updates from './update'
  import type { Command } from './Palette.svelte'

  // `before` saves what is typed and warns about running programs; false means not now.
  let { before }: { before: () => Promise<boolean> } = $props()

  const HOUR = 60 * 60 * 1000, DAY = 24 * HOUR
  // When to count a day from. A failed look is put back so that it is due again in an hour.
  const looked = (at: number) => localStorage.setItem('orbis-update-checked', String(at))
  let offered = $state(false)
  let auto = $state(localStorage.getItem('orbis-update') !== 'off')
  let ready = $state<updates.Ready | null>(null) // shown until Later
  let said = $state('') // the answer to something the person asked for
  let busy = $state<'' | 'download' | 'install'>('')
  let wait = $state<HTMLDialogElement>()
  const text = $derived(
    said || (!ready ? ''
      : busy === 'download' ? `Downloading Orbis ${ready.version}…`
      : ready.downloaded ? `Orbis ${ready.version} is downloaded.`
      : `Orbis ${ready.version} is available. ${ready.blocked ?? ''}`),
  )

  /** A button of the line took the focus, and may be gone now: the editor or the page has it back. */
  async function back() {
    await tick()
    const page = document.querySelector<HTMLElement>('.stage .cm-content') ?? document.querySelector<HTMLElement>('.stage')
    if (page && !page.matches('.cm-content')) page.tabIndex = -1
    page?.focus({ preventScroll: true })
  }
  let percent = $state(0)
  let warned = false // that others would be closed

  /** By itself at most once a day, and silent unless there is something; `asked` always answers. */
  async function look(asked: boolean) {
    const last = Number(localStorage.getItem('orbis-update-checked'))
    if (busy || (!asked && (!auto || (last <= Date.now() && Date.now() - last < DAY)))) return
    if (asked) { ready = null; said = 'Checking for updates…' }
    warned = false
    try {
      const found = await updates.check()
      looked(Date.now())
      if (found) { ready = found; said = '' }
      else if (asked) said = 'Orbis is up to date.'
    } catch {
      looked(Date.now() - DAY + HOUR)
      if (asked) said = 'Couldn’t check for updates. Check your internet connection, then try again.'
    }
  }

  /** Only fetches the file: restarting is a second click, when the person is ready for it. */
  async function download() {
    said = ''
    busy = 'download'
    percent = 0
    back()
    try {
      await updates.download((p) => (percent = p))
      ready!.downloaded = true
    } catch {
      said = 'Couldn’t install the update. Orbis hasn’t changed. Try again later.'
    }
    busy = ''
  }

  async function restart() {
    said = ''
    // From here nothing can be typed, so what gets saved is all there is.
    busy = 'install'
    wait!.showModal()
    try {
      if (!warned && (await updates.others())) {
        warned = true
        said = 'Another Orbis window or an agent is using Orbis. Click Restart to install again to close it.'
      } else if (await before()) await updates.install()
    } catch (e) {
      // How far an install got before failing differs by system, so nothing is claimed about it.
      said = /^(Close quick capture|Orbis was moved to )/.test(String(e)) ? String(e) : 'Couldn’t install the update. Try again later.'
      if (said.startsWith('Orbis was moved to ')) ready = null // trying again can't work, and would hide where it is
    }
    busy = ''
    wait?.close()
    back()
  }

  function dismiss() {
    ready = null
    said = ''
    warned = false
    back()
  }

  /** Closing Orbis now could leave half a program behind. */
  export const installing = () => busy === 'install'

  export function commands(): Command[] {
    if (!offered) return []
    return [
      { label: 'Check for updates', icon: 'settings', words: 'upgrade new version settings preferences', run: () => look(true) },
      { label: `Check for updates automatically: ${auto ? 'on' : 'off'}`, icon: 'settings', words: 'upgrade settings preferences', run: () => {
        auto = !auto
        localStorage.setItem('orbis-update', auto ? 'on' : 'off')
        ready = null
        said = auto ? 'Orbis will check once a day.' : 'Orbis won’t check for updates by itself.'
      } },
    ]
  }

  onMount(() => {
    updates.offered().then((yes) => { offered = yes; if (yes) look(false) }, () => {})
    // An app left open for days still looks once a day.
    const again = setInterval(() => offered && look(false), HOUR / 6)
    return () => clearInterval(again)
  })
</script>

<!-- Always there, so that a screen reader hears what appears in it. -->
<div class={['update', { shown: text }]}>
  <span role="status">{text}</span>
  {#if busy === 'download' && percent}<span>{percent}%</span>{/if}
  {#if ready && !busy}
    {#if ready.blocked}
      <button onclick={() => api.openExternal(updates.PAGE).catch(() => (said = `Couldn’t open ${updates.PAGE}`))}>Download page</button>
    {:else if ready.downloaded}
      <button onclick={restart}>Restart to install</button>
    {:else}
      <button onclick={download}>Download</button>
    {/if}
    <button onclick={dismiss}>Later</button>
  {:else if said && !busy}
    <button onclick={dismiss}>Dismiss</button>
  {/if}
</div>

<!-- A second Escape closes a dialog whatever `cancel` says, so it is opened again. -->
<dialog bind:this={wait} aria-labelledby="update-title" oncancel={(e) => e.preventDefault()} onclose={() => busy === 'install' && wait!.showModal()}>
  <h2 id="update-title">Installing Orbis {ready?.version}</h2>
  <p>Orbis restarts by itself.</p>
</dialog>

<style>
  .update.shown { display: flex; flex: none; align-items: center; gap: var(--s3); padding: 4px 14px 4px 22px; border-top: 1px solid var(--line); background: var(--sheet-2); color: var(--ink-2); }
  [role="status"] { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  button { flex: none; }
  dialog { width: min(420px, calc(100vw - 32px)); padding: 20px 24px; border: 0; border-radius: 14px; background: var(--sheet); color: var(--ink); box-shadow: 0 18px 60px #17122b66; }
  dialog::backdrop { background: #17122b66; }
  h2 { margin: 0 0 8px; font-size: 22px; font-weight: 700; }
  dialog p { margin: 0; color: var(--ink-2); }
</style>
