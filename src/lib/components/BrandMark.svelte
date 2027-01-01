<script lang="ts">
  import { small } from '$lib/brand-marks.json';
  // The mark, Wing, as it is drawn for small sizes: its wings follow the text color and the kite over
  // them the accent. App icons are generated from the same drawings by scripts/brand-icons.mjs.
  let { size = 18 }: { size?: number } = $props();
</script>

<svg class="brand-mark" width={size} height={size} viewBox="0 0 64 64" aria-hidden="true">
  <path class="kite" d={small.kite} />
  <path class="wings" d={small.wings} />
</svg>

<style>
  .brand-mark {
    flex-shrink: 0;
    overflow: visible;
  }
  .wings {
    fill: currentColor;
  }
  .kite {
    fill: var(--accent-strong);
  }
</style>
