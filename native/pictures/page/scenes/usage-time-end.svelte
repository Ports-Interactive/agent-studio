<script module lang="ts">
  /** The last parts of the report, once it is scrolled to its end. */
  export const measures = {
    total: '.hero > .total',
    'part/kinds': '.card:has(#time-kinds)',
    'part/commands': '.card:has(#time-commands)',
    'more/commands': '.card:has(#time-commands) .show-more',
    'part/calls': '.pair:has(*)',
    'more/ran': '.card:has(#time-ran) .show-more',
  };
</script>

<script lang="ts">
  import Time from './usage-time.svelte';
</script>

<Time />
