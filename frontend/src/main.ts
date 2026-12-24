import '@fontsource-variable/literata'
import '@fontsource-variable/figtree'
import '@fontsource-variable/instrument-sans'
import '@fontsource-variable/hanken-grotesk'
import '@fontsource-variable/jetbrains-mono'
import './style.css'
import './prose.css'
import { mount } from 'svelte'
import App from './App.svelte'
import Presenter from './lib/Presenter.svelte'
import Capture from './lib/Capture.svelte'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { ready } from './lib/api'

const target = document.getElementById('app')!
// The same page in three windows: by label in the app, by address in a plain browser.
const view = isTauri() ? getCurrentWindow().label : location.hash.slice(1)
if (view === 'presenter') mount(Presenter, { target })
else {
  if (view === 'capture') {
    document.documentElement.dataset.theme = localStorage.getItem('orbis-theme') || ''
    document.documentElement.dataset.look = localStorage.getItem('orbis-look') || ''
  }
  ready.then(() => mount(view === 'capture' ? Capture : App, { target }))
}
