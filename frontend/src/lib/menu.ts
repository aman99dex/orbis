/** Menu behaviour: focus the first item, arrow keys, Escape and outside click close it. */
export function menu(node: HTMLElement, close: () => void) {
  const opener = document.activeElement as HTMLElement | null
  const items = () => [...node.querySelectorAll<HTMLElement>('[role^="menuitem"]')]
  items()[0]?.focus()
  const done = (restore: boolean) => { close(); if (restore) opener?.focus() }
  const key = (e: KeyboardEvent) => {
    const all = items(), i = all.indexOf(document.activeElement as HTMLElement)
    const to = e.key === 'ArrowDown' ? i + 1 : e.key === 'ArrowUp' ? i - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? -1 : null
    if (to !== null) { e.preventDefault(); all.at(to % all.length)?.focus() }
    else if (e.key === 'Escape' || e.key === 'Tab') { e.preventDefault(); done(true) }
    else return
    e.stopPropagation()
  }
  // The opener toggles the menu itself, so a press on it is not "outside".
  const outside = (e: PointerEvent) => { if (!node.contains(e.target as Node) && !opener?.contains(e.target as Node)) done(false) }
  node.addEventListener('keydown', key)
  window.addEventListener('pointerdown', outside, true)
  window.addEventListener('blur', close)
  return { destroy() { window.removeEventListener('pointerdown', outside, true); window.removeEventListener('blur', close) } }
}
