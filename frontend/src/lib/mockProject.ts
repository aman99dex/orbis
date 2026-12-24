// The project scripts for the browser mock: a check puts its own in window.__mock.scripts.
import type { With } from './mock'

export const projectCommands = (_: With): Record<string, (a: any) => unknown> => ({
  project_scripts: () => (window as any).__mock.broken ? Promise.reject('broken') : ({ scripts: (window as any).__mock.scripts ?? [], more: !!(window as any).__mock.more }),
})
