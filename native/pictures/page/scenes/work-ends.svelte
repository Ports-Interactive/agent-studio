<script module lang="ts">
  export const measures = {
    'stopped/work//history': `#stopped .activity-summary > summary`,
    'stopped/work//collapse': `#stopped .collapse-history`,
    'stopped/work//tools:read1/row': `#stopped .activity-group > summary`,
    'failed/work//history': `#failed .activity-summary > summary`,
    'failed/work//collapse': `#failed .collapse-history`,
    'failed/work//tools:read1/row': `#failed .activity-group > summary`,
    'limited/work//history': `#limited .activity-summary > summary`,
    'limited/work//collapse': `#limited .collapse-history`,
    'limited/work//tools:read1/row': `#limited .activity-group > summary`,
  };
</script>

<script lang="ts">
  import Work from '../Work.svelte';
</script>

<Work replies={['stopped', 'failed', 'limited']} />
