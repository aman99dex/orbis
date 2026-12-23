import {cpSync} from 'node:fs'
import {createRequire} from 'node:module'
import {dirname, join} from 'node:path'
import {fileURLToPath} from 'node:url'
import {defineConfig, type Plugin} from 'vite'
import {svelte} from '@sveltejs/vite-plugin-svelte'

// Excalidraw's fonts ship with the app (public/excalidraw, ignored by git): without them it goes to a CDN.
const drawingFonts = (): Plugin => ({
  name: 'orbis-drawing-fonts',
  // `config`, not later: the dev server lists public/ before the build hooks run
  config() {
    const entry = createRequire(import.meta.url).resolve('@excalidraw/excalidraw')
    cpSync(join(dirname(entry), 'fonts'), fileURLToPath(new URL('public/excalidraw/fonts', import.meta.url)), {recursive: true})
  },
})

// https://vitejs.dev/config/
export default defineConfig({
  plugins: [svelte(), drawingFonts()],
  clearScreen: false,
  // otherwise found only when the first drawing opens, and the dev server re-bundles under the running page
  optimizeDeps: {include: ['@excalidraw/excalidraw', 'react', 'react-dom/client']},
  server: {port: 5173, strictPort: true}
})
