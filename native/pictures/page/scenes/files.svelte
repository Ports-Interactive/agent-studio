<script module lang="ts">
  export { shows as ready } from '../Shown.svelte';
  const card = (at: number) => `.sent-files:nth-child(${at}) .file-card`;
  export const measures = {
    'table/run/table/2/0/expand': `${card(1)} .file-card-action`,
    'table/run/table/2/0/preview': `${card(1)} .table-preview`,
    'document/run/document/2/0/expand': `${card(2)} .file-card-action`,
    'document/run/document/2/0/preview': `${card(2)} .document-preview`,
    unknown: '.unknown-file',
    caption: 'figcaption',
  };
</script>

<script lang="ts">
  import Shown from '../Shown.svelte';
</script>

<Shown sets={[['table'], ['document'], ['unknown']]} />
