// The project scripts for the browser mock: a check puts its own in window.__mock.scripts.
import type { With } from './mock'

export const projectCommands = (_: With): Record<string, (a: any) => unknown> => ({
  // The page project.rs would serve, as an address of its own.
  preview_open: ({ address }) => `data:text/html;charset=utf-8,${encodeURIComponent(`<style>html,body{margin:0;height:100%;overflow:hidden}iframe{display:block;width:100%;height:100%;border:0;background:#fff}</style><iframe src="${address.replace(/&/g, '&amp;').replace(/"/g, '&quot;')}" sandbox="allow-scripts allow-forms" allow="focus-without-user-activation 'none'" referrerpolicy="no-referrer"></iframe>`)}`,
  project_scripts: () => (window as any).__mock.broken ? Promise.reject('broken') : ({ scripts: (window as any).__mock.scripts ?? [], more: !!(window as any).__mock.more }),
})
