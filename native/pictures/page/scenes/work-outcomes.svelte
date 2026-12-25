<script module lang="ts">
  export const measures = {
    'outcomes/work//tool:o1/row': `#outcomes .tool-card:nth-child(1) > summary`,
    'outcomes/work//tool:o2/row': `#outcomes .tool-card:nth-child(2) > summary`,
    'outcomes/work//tool:o3/row': `#outcomes .tool-card:nth-child(3) > summary`,
    'outcomes/work//tool:o4/row': `#outcomes .tool-card:nth-child(4) > summary`,
    'outcomes/work//tools:o1/row': `#outcomes .activity-group > summary`,
    'outcomes/work//tool:o5/row': `#outcomes .tool-card:nth-child(5) > summary`,
    'outcomes/work//tool:o6/row': `#outcomes .live-row > summary`,
  };
</script>

<script lang="ts">
  import Work from '../Work.svelte';
</script>

<Work replies={['outcomes']} />
