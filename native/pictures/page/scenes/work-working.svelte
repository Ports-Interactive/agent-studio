<script module lang="ts">
  export const measures = {
    'working/footer/time': `#working .footer-controls > :nth-child(1)`,
    'working/footer/plan-toggle': `#working .footer-controls > :nth-child(2)`,
    'working/footer/workflow:f1-toggle': `#working .footer-controls > :nth-child(3)`,
    'working/footer/subagents-toggle': `#working .footer-controls > :nth-child(4)`,
    'working/footer/background-toggle': `#working .footer-controls > :nth-child(5)`,
    'working/footer/plan-panel': `#working .progress-panel:nth-of-type(2):not([hidden])`,
    'working/footer/workflow:f1-panel': `#working .progress-panel:nth-of-type(3):not([hidden])`,
    'working/footer/subagents-panel': `#working .progress-panel:nth-of-type(4):not([hidden])`,
    'working/footer/background-panel': `#working .progress-panel:nth-of-type(5):not([hidden])`,
    'working/footer/agent::reader': `#working .running-subagents li:nth-child(1) button`,
    'working/footer/agent::tests': `#working .running-subagents li:nth-child(2) button`,
    'working/footer/workflow:f1/agent:1': `#working .workflow-agent:nth-of-type(1) > summary`,
  };
</script>

<script lang="ts">
  import Footers from '../Footers.svelte';
</script>

<Footers replies={['working']} />
