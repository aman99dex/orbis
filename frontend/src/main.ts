import '@fontsource-variable/literata'
import '@fontsource-variable/sofia-sans-semi-condensed'
import './style.css'
import './prose.css'
import { mount } from 'svelte'
import App from './App.svelte'
import { ready } from './lib/api'

ready.then(() => mount(App, { target: document.getElementById('app')! }))
