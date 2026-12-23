<script module lang="ts">
  /** All of a report that shows at once. */
  export const measures = {
    'time-report': '.time-dialog',
    copy: '.time-dialog .quiet-button',
    scopes: '.scope > .tabs',
    'time-scope/reply': '.scope > .tabs button:last-child',
    earlier: '.stepper .icon-button:first-child',
    later: '.stepper .icon-button:last-child',
    'time-report/chat/replies/1/opens': '#time-report-body ol.rows li:nth-child(2) button',
    total: '.hero > .total',
    families: '.hero > .families',
    ribbon: '.ribbon',
    'part/timeline': '.card:has(#time-timeline)',
    'part/steps': '.card:has(#time-steps)',
    'part/kinds': '.card:has(#time-kinds)',
    'part/commands': '.card:has(#time-commands)',
    'part/calls': '.pair:has(*)',
  };
</script>

<script lang="ts">
  import Time from './usage-time.svelte';
</script>

<Time />
