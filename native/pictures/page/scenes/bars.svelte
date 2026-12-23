<script module lang="ts">
  export const measures = {};
</script>

<script lang="ts">
  // What fills a bar by so little, or by so nearly all, that the bar's own round ends cut it.
  import ResourceTracker from '$lib/components/ResourceTracker.svelte';
  import TimeMakeup from '$lib/components/TimeMakeup.svelte';
  import type { ResourceUsage } from '$lib/resource-usage';
  import { bars } from '../../scenes/bars.mjs';

  const usage = (share: number): ResourceUsage => ({
    at: 0,
    cores: 1,
    cpu: { total: Math.min(100, share * 2), studio: share },
    memory: { total: 100, used: 100, studio: share },
    gpu: { total: share, studio: 0 },
  });
  const makeup = (first: number) =>
    [
      { family: 'model', name: 'Model', ms: first },
      { family: 'work', name: 'Commands and tools', ms: 100 - first },
    ].map((part) => ({ ...part, share: part.ms / 100 })) as never;
</script>

{#each bars as share, at (share)}
  {@const top = `${20 + at * 44}px`}
  <div class="at" style:top style:left="20px" style:width="180px">
    <div class="usage-meter compact-meter">
      <i class="quota-fill tone-good" style:width={`${share}%`}></i>
    </div>
  </div>
  <div class="at" style:top style:left="220px" style:width="180px">
    <div class="usage-meter compact-meter over-guide">
      <i class="quota-fill tone-watch" style:width={`${share}%`}></i>
      <span class="recommended-fill" style:width={`${share / 2}%`}></span>
      <span class="chat-share" style:left={`${share / 2}%`} style:width={`${share / 2}%`}></span>
    </div>
  </div>
  <div class="at wide" style:top style:left="420px" style:width="260px">
    <ResourceTracker usage={usage(share)} variant="bars" open={() => {}} />
  </div>
  <div class="at" style:top style:left="700px">
    <ResourceTracker usage={usage(share)} variant="compact" open={() => {}} />
  </div>
  <div class="at" style:top style:left="760px" style:width="180px">
    <TimeMakeup makeup={makeup(share)} />
  </div>
  <div class="at" style:top style:left="960px" style:width="180px">
    <TimeMakeup makeup={makeup(100 - share)} scale={share / 100} tall />
  </div>
{/each}

<style>
  .at {
    position: absolute;
  }
  .wide {
    display: grid;
  }
</style>
