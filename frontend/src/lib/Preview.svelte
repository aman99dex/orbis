<script lang="ts">
  import * as api from './api'
  // A local site, sealed. The frame here holds a page of Orbis's own (project.rs), the only one that
  // may frame this computer's ports, and that page holds the site. It never gets allow-same-origin: with a real origin the page could call
  // Tauri (Windows puts the key into every frame) and read what is queued for the app, such as
  // terminal output, which Tauri hands out without a permission. An opaque origin is refused outright.
  // The price: no storage or cookies, and dev servers that check the origin (vite's and webpack's
  // do) refuse it their scripts, so "Open in browser" is always at hand. No popups, top navigation, modals or downloads either.
  let { address, onback, onexternal }: { address: string; onback: () => void; onexternal: (url: string) => void } = $props()
  let again = $state(0)

  // The address is said anew for every look: each page is given out once.
  async function wrapper(of: string) {
    const path = await api.call<string>('preview_open', { address: of })
    return path.startsWith('data:') ? path : api.vaultURL(path) // the browser mock gives the page itself
  }

  // A short window has no room for the terminal as well: it is put away, and its programs go on.
  // Back then gets focus, as the button that opened the preview is gone.
  function opened(back: HTMLButtonElement) {
    if (innerHeight <= 600) document.querySelector<HTMLButtonElement>('.terminal [aria-label="Hide the terminal"]')?.click()
    back.focus()
  }
</script>

<div class="preview">
  <div class="bar">
    <button {@attach opened} onclick={onback}>Back</button>
    <span class="address" title={address}>Opened at {address}</span>
    <button onclick={() => again++}>Reload</button>
    <button class="do" onclick={() => onexternal(address)}>Open in browser</button>
  </div>
  <p>It can't use Orbis, the terminal or your notes' text. Blank page? Some servers, Vite among them, refuse a sealed preview.</p>
  <div class="frame">
    {#key `${again} ${address}`}
      {#await wrapper(address) then src}
        <iframe title="Preview of {address}" {src} sandbox="allow-scripts allow-forms" allow="focus-without-user-activation 'none'" referrerpolicy="no-referrer"></iframe>
      {:catch e}
        <p role="alert">{String(e)}</p>
      {/await}
    {/key}
  </div>
</div>

<style>
  .preview { position: absolute; inset: 0; display: flex; flex-direction: column; min-width: 0; }
  .bar { display: flex; flex: none; align-items: center; gap: 4px; padding: 0 8px; }
  .bar button { flex: none; }
  .bar .do { border: 1.5px solid var(--line); }
  .address { flex: 1; min-width: 0; padding: 0 8px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font: 13px var(--mono); }
  p { flex: none; margin: 0; padding: 2px 16px 6px; font-size: 14px; color: var(--ink-2); }
  .frame { flex: 1; min-height: 0; position: relative; border-top: 1px solid var(--line); }
  iframe { position: absolute; inset: 0; width: 100%; height: 100%; border: 0; background: #fff; }
</style>
