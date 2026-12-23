<script module lang="ts">
  import { readNothing } from '../transport';

  readNothing();
  export const measures = {
    'table/run/table/2/0/preview': '.table-preview',
    'document/run/document/2/0/preview': '.document-preview',
    'pane/comparison/run/pair/i0,i1/Chat 0': '.compare-pane:nth-child(1)',
  };
</script>

<script lang="ts">
  import Shown from '../Shown.svelte';
</script>

<Shown sets={[['table'], ['document'], ['pair']]} />
