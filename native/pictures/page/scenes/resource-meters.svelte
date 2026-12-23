<script module lang="ts">
  export const measures = {
    'resources-meters': ':is(.resource-tracker, .resource-compact)',
    'resources-button': '.resource-button',
  };
</script>

<script lang="ts">
  // The sidebar's foot of src/routes/+page.svelte with its meters alone, as the look has them.
  import { appearance } from '$lib/appearance.svelte';
  import ResourceTracker from '$lib/components/ResourceTracker.svelte';
  import { resourceUsage } from '$lib/resource-usage';
  import data from '../../workspaces/resources.json';

  const usage = resourceUsage(data.usage)!;
  const style = appearance.settings.resourceMeters;
</script>

<div class="sidebar-tools foot">
  {#if style !== 'off'}<ResourceTracker {usage} variant={style} open={() => {}} />{/if}
</div>

<style>
  .foot {
    position: absolute;
    top: 24px;
    left: 24px;
    width: 232px;
  }
</style>
