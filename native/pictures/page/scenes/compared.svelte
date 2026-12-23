<script module lang="ts">
  export { shows as ready } from '../Shown.svelte';
  const pair = '.sent-files:nth-child(1) .compare-view';
  const bar = 'compare-bar/comparison/run/pair/i0,i1/Chat';
  const button = (name: string) => `${pair} [aria-label="${name}"]`;
  export const measures = {
    [`${bar}/Zoom in`]: button('Zoom in'),
    [`${bar}/Zoom out`]: button('Zoom out'),
    [`${bar}/Reset views`]: button('Reset views'),
    [`${bar}/Expand comparison`]: button('Expand comparison'),
    [`${bar}/modes/Free`]: `${pair} [data-synced="false"]`,
    [`${bar}/modes/Synced`]: `${pair} [data-synced="true"]`,
    'pane/comparison/run/pair/i0,i1/Chat 0': `${pair} .compare-pane:nth-child(1)`,
    'pane/comparison/run/pair/i0,i1/Chat 1': `${pair} .compare-pane:nth-child(2)`,
    'pane/comparison/run/four/i0,i1,i2,i3/Chat 3':
      '.sent-files:nth-child(2) .compare-pane:nth-child(4)',
  };
</script>

<script lang="ts">
  import Shown from '../Shown.svelte';
</script>

<Shown sets={[['pair'], ['four']]} />
