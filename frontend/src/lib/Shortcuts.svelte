<script lang="ts">
  import Icon from './Icon.svelte'
  import { modKey, os } from './platform'

  let { capture }: { capture: string } = $props()
  let dialog = $state<HTMLDialogElement>()
  export const show = () => (dialog?.open ? dialog.close() : dialog?.showModal())

  const m = modKey
  // Each row is checked against App.svelte, Editor.svelte, Sidebar.svelte, Slides.svelte and CodeMirror's basicSetup.
  const groups = $derived<[string, [string, string][]][]>([
    ['Anywhere', [
      [`${m} K`, 'Search files and commands'], [`${m} N`, 'New note'], [`${m} Shift F`, 'Find and replace in all notes'], [`${m} E`, 'Edit or read'], [`${m} W`, 'Close the tab'],
      [os === 'mac' ? '⌘ [  /  ⌘ ]' : 'Alt ←  /  Alt →', 'Back or forward (also the mouse’s side buttons)'],
      ['Ctrl Tab', 'Next tab (with Shift: previous)'], [`${m} D`, 'Today’s note (outside the editor)'], [`${m} G`, 'Connections (outside the editor)'],
      ['F5', 'Present'], [`${m} Enter`, 'Commit (in the Git message box)'], ['F6', 'Go to the other side (with two files open)'], [`${m} .`, 'Focus mode'], ['Ctrl `', 'Show or hide the terminal'], ['Ctrl Shift `', 'New terminal'], [`${m} =  /  ${m} -`, 'Larger or smaller note text'], [`${m} 0`, 'Normal text size'], [`${m} /`, 'This list'],
      ...(capture === 'off' ? [] : [[capture.replace('CommandOrControl', m).replace(/\+/g, ' '), 'Quick capture, from any app'] as [string, string]]),
    ]],
    ['Writing', [
      [`${m} S`, 'Save now'], [`${m} B`, 'Bold'], [`${m} I`, 'Italic'], [`${m} Shift K`, 'Link'], [`${m} F`, 'Find and replace'],
      [`${m} D`, 'Select the next match'], [`${m} Z`, 'Undo'], [os === 'mac' ? '⌘ Shift Z' : 'Ctrl Y', 'Redo'], [`${m} Shift V`, 'Paste as plain text'],
      ['Alt ↑ ↓', 'Move the line'], [os === 'mac' ? '⌘ Alt [  /  ]' : 'Ctrl Shift [  /  ]', 'Fold or unfold the section'], ['Tab', 'Next table cell'], ['/', 'Insert menu'], ['[[', 'Link a note'], [`${m} click`, 'Follow a link'],
    ]],
    ['Code, with code help on', [[`F12  /  ${m} click`, 'Go to where a name is defined'], ['F8', 'Next mistake']]],
    ['Terminal', [
      ...(os === 'mac' ? [['⌘ C  /  ⌘ V', 'Copy and paste']] : os === 'windows' ? [['Ctrl C', 'Copy what is selected; otherwise stop the program'], ['Ctrl V', 'Paste']] : [['Ctrl Shift C  /  V', 'Copy and paste']]) as [string, string][],
      [os === 'mac' ? '⌘ F' : 'Ctrl Shift F', 'Find in the output'], [`${m} click`, 'Open a file or link that was printed'],
    ]],
    ['File list', [['↑ ↓ ← →', 'Move and open folders'], ['Enter', 'Open'], ['F2', 'Rename'], ['Drag', 'Move a file or folder'], ['Delete', 'Move to recycle bin'], ['Shift F10', 'More actions']]],
    ['Slides', [['← →', 'Previous or next slide'], ['Home  End', 'First or last slide'], ['Shift S', 'Presenter view'], ['?', 'All presenting keys'], ['Esc', 'Stop presenting']]],
  ])
</script>

<dialog bind:this={dialog} aria-labelledby="keys-title">
  <header>
    <h2 id="keys-title">Keyboard shortcuts</h2>
    <button aria-label="Close" onclick={() => dialog?.close()}><Icon name="close" /></button>
  </header>
  {#each groups as [name, rows] (name)}
    <h3>{name}</h3>
    <dl>
      {#each rows as [keys, what] (what)}<dt><kbd>{keys}</kbd></dt><dd>{what}</dd>{/each}
    </dl>
  {/each}
</dialog>

<style>
  dialog { width: min(520px, calc(100vw - 32px)); max-height: calc(100vh - 32px); overflow-y: auto; padding: 18px 22px 20px; border: 0; border-radius: 14px; background: var(--sheet); color: var(--ink); box-shadow: 0 18px 60px #17122b66; }
  dialog::backdrop { background: #17122b66; }
  header { display: flex; align-items: center; }
  h2 { flex: 1; margin: 0; font-size: 24px; font-weight: 800; }
  header button { display: flex; padding: 6px; }
  h3 { margin: 14px 0 6px; font-size: 16px; }
  dl { display: grid; grid-template-columns: minmax(130px, auto) 1fr; gap: 5px 16px; margin: 0; font-size: 15px; }
  dt, dd { margin: 0; }
  dd { color: var(--ink-2); }
</style>
