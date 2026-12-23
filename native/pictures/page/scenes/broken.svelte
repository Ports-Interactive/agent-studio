<script module lang="ts">
  export { shows as ready } from '../Shown.svelte';
  export const measures = {
    'reply/run/broken/0/0/retry': '.image-retry',
    'retry-table/run/broken/2/0': '.table-retry',
  };
</script>

<script lang="ts">
  import Shown from '../Shown.svelte';
</script>

<Shown sets={[['broken'], ['brokenPair']]} />
