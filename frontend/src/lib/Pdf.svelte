<script lang="ts">
  // Linux only (no built-in PDF viewer there). Pages are drawn as they scroll near, and dropped again.
  import { onMount } from 'svelte'
  import * as pdfjs from 'pdfjs-dist/legacy/build/pdf.mjs' // legacy: older WebKitGTK
  import worker from 'pdfjs-dist/legacy/build/pdf.worker.min.mjs?url'
  import { onScale } from './platform'

  pdfjs.GlobalWorkerOptions.workerSrc = worker

  let { url }: { url: string } = $props()
  let host: HTMLDivElement
  let error = $state('')

  onMount(() => {
    // ponytail: no text selection or cMaps (some CJK PDFs); add pdf.js's text layer and cmaps if asked
    const task = pdfjs.getDocument({ url })
    const seen = new IntersectionObserver((entries) => entries.forEach(async (e) => {
      const box = e.target as HTMLDivElement
      if (!e.isIntersecting) { box.replaceChildren(); return }
      if (box.firstChild) return
      const canvas = document.createElement('canvas')
      box.append(canvas)
      const page = await (await task.promise).getPage(Number(box.dataset.page))
      const base = page.getViewport({ scale: 1 })
      box.style.aspectRatio = `${base.width} / ${base.height}`
      const viewport = page.getViewport({ scale: (box.clientWidth * devicePixelRatio) / base.width })
      canvas.width = viewport.width
      canvas.height = viewport.height
      if (canvas.isConnected) await page.render({ canvas, viewport }).promise
    }), { root: host, rootMargin: '600px 0px' })

    task.promise.then(async (pdf) => {
      const first = (await pdf.getPage(1)).getViewport({ scale: 1 })
      for (let n = 1; n <= pdf.numPages; n++) {
        const box = document.createElement('div')
        box.className = 'page'
        box.dataset.page = String(n)
        box.style.aspectRatio = `${first.width} / ${first.height}`
        host.append(box)
        seen.observe(box)
      }
    }).catch((e) => (error = String(e)))

    // On a screen with other scaling the pages are drawn again: seen anew, each counts as scrolled to.
    const offScale = onScale(() => { for (const box of host.querySelectorAll('.page')) { box.replaceChildren(); seen.unobserve(box); seen.observe(box) } })
    return () => { offScale(); seen.disconnect(); task.destroy() }
  })
</script>

<div class="pdf" bind:this={host}>
  {#if error}<p role="alert">Couldn't show this PDF: {error}</p>{/if}
</div>

<style>
  .pdf { position: absolute; inset: 0; overflow-y: auto; padding: var(--s4); background: var(--sheet-2); }
  .pdf :global(.page) { max-width: 900px; margin: 0 auto var(--s3); background: #fff; }
  .pdf :global(canvas) { display: block; width: 100%; }
</style>
