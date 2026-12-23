import '@fontsource-variable/literata'
import '@fontsource-variable/sofia-sans-semi-condensed'
import './style.css'
import './prose.css'
import { mount } from 'svelte'
import App from './App.svelte'
import Presenter from './lib/Presenter.svelte'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { ready } from './lib/api'

const target = document.getElementById('app')!
// The second window of a talk (by label in the app, by address in a plain browser).
if (isTauri() ? getCurrentWindow().label === 'presenter' : location.hash === '#presenter') mount(Presenter, { target })
else ready.then(() => mount(App, { target }))
