<script lang="ts" module>
  let n = 0
</script>

<script lang="ts">
  // Symbol B, "Two orbits" (docs/design/mockup.src.html): you and your agent woven around one core.
  let { size = 28 }: { size?: number } = $props()
  const id = `weave${++n}`
</script>

<svg width={size} height={size} viewBox="0 0 128 128" aria-hidden="true">
  <defs>
    <clipPath id="{id}a"><rect x="50" y="22" width="28" height="26" /><rect x="50" y="80" width="28" height="26" /></clipPath>
    <clipPath id="{id}b"><rect x="48" y="20" width="32" height="30" /><rect x="48" y="78" width="32" height="30" /></clipPath>
  </defs>
  <rect width="128" height="128" rx="29" fill="#17122B" />
  <g fill="none" stroke-width="11">
    <ellipse cx="64" cy="64" rx="47" ry="21" transform="rotate(-45 64 64)" stroke="#CDB2FF" />
    <ellipse cx="64" cy="64" rx="47" ry="21" transform="rotate(45 64 64)" stroke="#17122B" stroke-width="19" />
    <ellipse cx="64" cy="64" rx="47" ry="21" transform="rotate(45 64 64)" stroke="#6FA8FF" />
    <g clip-path="url(#{id}a)"><ellipse cx="64" cy="64" rx="47" ry="21" transform="rotate(-45 64 64)" stroke="#17122B" stroke-width="19" /></g>
    <g clip-path="url(#{id}b)"><ellipse cx="64" cy="64" rx="47" ry="21" transform="rotate(-45 64 64)" stroke="#CDB2FF" /></g>
  </g>
  <circle cx="64" cy="64" r="9.5" fill="#FFF4D6" />
</svg>
