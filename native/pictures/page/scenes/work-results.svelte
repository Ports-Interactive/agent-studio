<script module lang="ts">
  export const measures = {
    'results/work//history': `#results .activity-summary > summary`,
    'results/work//tools:file/row': `#results .activity-group > summary`,
    'results/work//tool:file/row': `#results .tool-card:nth-child(1) > summary`,
    'results/work//result:file/panel': `#results .tool-card:nth-child(1) .result-panel`,
    'results/work//tool:tests/row': `#results .tool-card:nth-child(2) > summary`,
    'results/work//result:tests/panel': `#results .tool-card:nth-child(2) .result-panel`,
    'results/work//result:tests/expand': `#results .tool-card:nth-child(2) .result-section:nth-child(2) .result-action`,
    'results/work//tool:broken/row': `#results .tool-card:nth-child(3) > summary`,
    'results/work//result:broken/panel': `#results .tool-card:nth-child(3) .result-panel`,
    'results/work//tool:mcp/row': `#results .tool-card:nth-child(4) > summary`,
    'results/work//result:mcp/panel': `#results .tool-card:nth-child(4) .result-panel`,
    'results/work//tool:shot/row': `#results .tool-card:nth-child(5) > summary`,
    'results/work//result:shot/panel': `#results .tool-card:nth-child(5) .result-panel`,
    'results/work//tool:partial/row': `#results .tool-card:nth-child(6) > summary`,
    'results/work//result:partial/panel': `#results .tool-card:nth-child(6) .result-panel`,
    'results/work//tool:silent/row': `#results .tool-card:nth-child(7) > summary`,
    'results/work//result:silent/panel': `#results .tool-card:nth-child(7) .result-panel`,
    'results/work//tool:lost/row': `#results .tool-card:nth-child(8) > summary`,
    'results/work//result:lost/panel': `#results .tool-card:nth-child(8) .result-panel`,
    'results/work//tool:reading/row': `#results .tool-card:nth-child(9) > summary`,
    'results/work//result:reading/panel': `#results .tool-card:nth-child(9) .result-panel`,
    'results/work//tool:gone/row': `#results .tool-card:nth-child(10) > summary`,
    'results/work//result:gone/panel': `#results .tool-card:nth-child(10) .result-panel`,
    'results/work//tool:facts/row': `#results .tool-card:nth-child(11) > summary`,
    'results/work//result:facts/panel': `#results .tool-card:nth-child(11) .result-panel`,
    'results/work//tool:nothing/row': `#results .tool-card:nth-child(12) > summary`,
    'results/work//result:nothing/panel': `#results .tool-card:nth-child(12) .result-panel`,
    'results/work//tool:facts/facts': `#results .tool-card:nth-child(11) .tool-facts`,
  };
</script>

<script lang="ts">
  import Work from '../Work.svelte';
</script>

<Work replies={['results']} />
