<script module lang="ts">
  export { shows as ready } from '../Shown.svelte';
  const tile = (row: number, at: number) =>
    `.sent-files:nth-child(2) .gallery-row:nth-child(${row}) .gallery-tile:nth-child(${at}) button`;
  export const measures = {
    'reply/run/lone/0/0/open': '.sent-files:nth-child(1) .result-image button',
    'reply/run/lone/0/0/frame': '.sent-files:nth-child(1) .result-image',
    'reply/run/gallery/0/0/row 0/tile 0/open': tile(1, 1),
    'reply/run/gallery/0/0/row 0/tile 2/open': tile(1, 3),
    'reply/run/gallery/0/0/row 1/tile 0/open': tile(2, 1),
    'reply/run/gallery/0/0/row 1/tile 1/open': tile(2, 2),
    'reply/run/icon/0/0/open': '.sent-files:nth-child(3) .result-image button',
    caption: 'figcaption:not(.result-image figcaption)',
  };
</script>

<script lang="ts">
  import Shown from '../Shown.svelte';
</script>

<Shown sets={[['lone'], ['gallery'], ['icon'], ['before', 'after']]} />
