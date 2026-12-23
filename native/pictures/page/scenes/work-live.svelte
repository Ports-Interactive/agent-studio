<script module lang="ts">
  export const measures = {
    'live/work//comment/1': `#live .activity-timeline > :nth-child(1)`,
    'live/work//tools:read1/row': `#live .activity-timeline > :nth-child(2) .activity-group > summary`,
    'live/work//reasoning/5': `#live .activity-timeline > :nth-child(3)`,
    'live/work//tools:read3/row': `#live .activity-timeline > :nth-child(4) .activity-group > summary`,
    'live/work//comment/7': `#live .activity-timeline > :nth-child(5)`,
    'live/work//tools:edit1/row': `#live .activity-timeline > :nth-child(6) .activity-group > summary`,
    'live/work//compaction/0': `#live .activity-timeline > :nth-child(7)`,
    'live/work//tools:write1/row': `#live .activity-timeline > :nth-child(8) .activity-group > summary`,
    'live/work//comment/11': `#live .activity-timeline > :nth-child(9)`,
    'live/work//tools:git1/row': `#live .activity-timeline > :nth-child(10) > .live-item:nth-child(1) .activity-group > summary`,
    'live/work//tool:claude:agents/row': `#live .activity-timeline > :nth-child(10) > .live-item:nth-child(2) > .live-row > summary`,
    'live/work//tool:build1/row': `#live .activity-timeline > :nth-child(10) > .live-item:nth-child(3) > .live-row > summary`,
    'live/work//tool:mcp1/row': `#live .activity-timeline > :nth-child(10) > .live-item:nth-child(4) > .live-row > summary`,
    'live/work//tool:git1/row': `#live .activity-timeline > :nth-child(10) > .live-item:nth-child(1) .tool-card:nth-child(1) > summary`,
    'live/work//tool:git2/row': `#live .activity-timeline > :nth-child(10) > .live-item:nth-child(1) .tool-card:nth-child(2) > summary`,
    'live/work//tool:serve1/row': `#live .activity-timeline > :nth-child(10) > .live-item:nth-child(1) .tool-card:nth-child(3) > summary`,
    'live/work//result:build1/panel': `#live .activity-timeline > :nth-child(10) > .live-item:nth-child(3) .result-panel`,
    'live/work//agent:reader': `#live .activity-timeline > :nth-child(10) > .live-item:nth-child(2) .subagents li:nth-child(1) button`,
    'live/work//agent:tests': `#live .activity-timeline > :nth-child(10) > .live-item:nth-child(2) .subagents li:nth-child(2) button`,
    'live/work//agent:docs': `#live .activity-timeline > :nth-child(10) > .live-item:nth-child(2) .subagents li:nth-child(3) button`,
  };
</script>

<script lang="ts">
  import Work from '../Work.svelte';
</script>

<Work replies={['live']} />
