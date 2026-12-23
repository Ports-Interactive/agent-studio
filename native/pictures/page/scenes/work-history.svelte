<script module lang="ts">
  export const measures = {
    'ended/work//history': `#ended .activity-summary > summary`,
    'ended/work//collapse': `#ended .collapse-history`,
    'ended/work//comment/1': `#ended .activity-timeline > :nth-child(1)`,
    'ended/work//tools:read1/row': `#ended .activity-timeline > :nth-child(2) > summary`,
    'ended/work//reasoning/5': `#ended .activity-timeline > :nth-child(3)`,
    'ended/work//tools:read3/row': `#ended .activity-timeline > :nth-child(4) > summary`,
    'ended/work//comment/7': `#ended .activity-timeline > :nth-child(5)`,
    'ended/work//tools:edit1/row': `#ended .activity-timeline > :nth-child(6) > summary`,
    'ended/work//compaction/0': `#ended .activity-timeline > :nth-child(7)`,
    'ended/work//tools:write1/row': `#ended .activity-timeline > :nth-child(8) > summary`,
    'ended/work//note/11': `#ended .activity-timeline > :nth-child(9)`,
    'ended/work//tools:test2/row': `#ended .activity-timeline > :nth-child(10) > summary`,
    'ended/work//comment/16': `#ended .activity-timeline > :nth-child(11)`,
    'ended/work//tools:shot1/row': `#ended .activity-timeline > :nth-child(12) > summary`,
    'ended/work//tool:read1/row': `#ended .activity-timeline > :nth-child(2) .group-tools > :nth-child(1) > summary`,
    'ended/work//tool:read2/row': `#ended .activity-timeline > :nth-child(2) .group-tools > :nth-child(2) > summary`,
    'ended/work//tool:grep1/row': `#ended .activity-timeline > :nth-child(2) .group-tools > :nth-child(3) > summary`,
    'ended/work//tool:edit1/row': `#ended .activity-timeline > :nth-child(6) .group-tools > :nth-child(1) > summary`,
    'ended/work//tool:edit1/edited-0': `#ended .activity-timeline > :nth-child(6) .group-tools > :nth-child(1) .tool-diff`,
    'ended/work//tool:edit1/diff-0': `#ended .activity-timeline > :nth-child(6) .group-tools > :nth-child(1) .diff-scroll`,
    'ended/work//tool:write1/row': `#ended .activity-timeline > :nth-child(8) .group-tools > :nth-child(1) > summary`,
    'ended/work//tool:write1/edited-0': `#ended .activity-timeline > :nth-child(8) .group-tools > :nth-child(1) .tool-diff`,
    'ended/work//tool:test1/row': `#ended .activity-timeline > :nth-child(8) .group-tools > :nth-child(2) > summary`,
    'ended/work//result:test1/panel': `#ended .activity-timeline > :nth-child(8) .group-tools > :nth-child(2) .result-panel`,
    'ended/work//tool:test2/row': `#ended .activity-timeline > :nth-child(10) .group-tools > :nth-child(1) > summary`,
    'ended/work//tool:web1/row': `#ended .activity-timeline > :nth-child(10) .group-tools > :nth-child(2) > summary`,
    'ended/work//tool:web1/source-0': `#ended .activity-timeline > :nth-child(10) .group-tools > :nth-child(2) .tool-sources li:nth-child(1) a`,
    'ended/work//tool:web1/source-1': `#ended .activity-timeline > :nth-child(10) .group-tools > :nth-child(2) .tool-sources li:nth-child(2) a`,
    'ended/work//agent:reader': `#ended .activity-timeline > :nth-child(10) .group-tools > :nth-child(3) li:nth-child(1) button`,
    'ended/work//agent:tests': `#ended .activity-timeline > :nth-child(10) .group-tools > :nth-child(3) li:nth-child(2) button`,
    'ended/work//agent:docs': `#ended .activity-timeline > :nth-child(10) .group-tools > :nth-child(3) li:nth-child(3) button`,
  };
</script>

<script lang="ts">
  import Work from '../Work.svelte';
</script>

<Work replies={['ended']} />
