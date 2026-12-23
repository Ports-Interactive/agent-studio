<script module lang="ts">
  export { shows as ready } from '../Shown.svelte';
  export const measures = {
    'model-bar/run/far/1/0/expand': '.model-view [aria-label^="Expand"]',
    'play-video/run/far/2/0': '.video-start',
    'sound/run/far/2/1/play': '.audio-play',
  };
</script>

<script lang="ts">
  import Shown from '../Shown.svelte';
</script>

<Shown sets={[['far']]} width={480} connectionId="far" />
