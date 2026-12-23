import '@fontsource-variable/literata'
import '@fontsource-variable/sofia-sans-semi-condensed'
import './style.css'
import './prose.css'
import { mount } from 'svelte'
import App from './App.svelte'
import Capture from './lib/Capture.svelte'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { ready } from './lib/api'

// The quick-capture window loads the same page; in a browser during development it is `#capture`.
const capture = isTauri() ? getCurrentWindow().label === 'capture' : location.hash === '#capture'
if (capture) document.documentElement.dataset.theme = localStorage.getItem('orbis-theme') || ''

ready.then(() => mount(capture ? Capture : App, { target: document.getElementById('app')! }))
