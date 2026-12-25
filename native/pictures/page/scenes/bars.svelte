<script module lang="ts">
  export const measures = {};
</script>

<script lang="ts">
  // What fills a bar by so little, or by so nearly all, that the bar's own round ends cut it.
  import TimeMakeup from '$lib/components/TimeMakeup.svelte';
  import { bars } from '../../scenes/bars.mjs';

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
  <div class="at" style:top style:left="420px" style:width="180px">
    <TimeMakeup makeup={makeup(share)} />
  </div>
  <div class="at" style:top style:left="620px" style:width="180px">
    <TimeMakeup makeup={makeup(100 - share)} scale={share / 100} tall />
  </div>
{/each}

<style>
  .at {
    position: absolute;
  }
</style>
