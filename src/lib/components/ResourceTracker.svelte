<script lang="ts">
  // The CPU, memory and GPU meters at the foot of the sidebar (src/lib/resource-usage.ts): each
  // bar is the computer's use, Agent Studio's part of it in the accent and the rest in gray. A
  // press opens the details.
  import { resourceMeters, type ResourceUsage } from '$lib/resource-usage';

  let {
    usage,
    open,
  }: {
    usage: ResourceUsage;
    open: () => void;
  } = $props();
  const meters = $derived(resourceMeters(usage));
</script>

<button
  type="button"
  class="resource-tracker"
  title={meters.map((m) => m.text).join('\n')}
  aria-label={`Resources: ${meters.map((m) => m.text).join('; ')}`}
  aria-haspopup="dialog"
  style:--meters={meters.length}
  onclick={open}
>
  {#each meters as meter (meter.kind)}
    <span class="meter" data-kind={meter.kind} aria-hidden="true">
      <span class="meter-head">
        <span class="meter-name">{meter.name}</span>
        <span class="meter-value">{meter.value}</span>
      </span>
      <span class="meter-track">
        <span class="meter-part rest" style:transform={`scaleX(${meter.total})`}></span>
        <span class="meter-part studio" style:transform={`scaleX(${meter.studio})`}></span>
      </span>
    </span>
  {/each}
</button>

<style>
  .resource-tracker {
    flex: 1 0 100%;
    display: grid;
    grid-template-columns: repeat(var(--meters), minmax(0, 1fr));
    gap: 10px;
    min-width: 0;
    margin-bottom: 4px;
    padding: 6px 8px 7px;
    border-radius: var(--radius-md);
    color: var(--text-muted);
    font-size: var(--text-xs);
    text-align: start;
  }
  .resource-tracker:hover {
    background: var(--hover);
  }
  .meter {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
  }
  .meter-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 4px;
    line-height: 1;
    white-space: nowrap;
  }
  .meter-name {
    min-width: 0;
    overflow: hidden;
  }
  .meter-value {
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }
  .resource-tracker:hover .meter-value {
    color: var(--text);
  }
  .meter-track {
    position: relative;
    height: 4px;
    border-radius: 999px;
    background: var(--meter-track);
    overflow: hidden;
  }
  .meter-part {
    position: absolute;
    inset: 0;
    transform-origin: left center;
    transition: transform var(--duration-slow) var(--ease-out);
  }
  .rest {
    background: var(--chart-rest);
  }
  .studio {
    background: var(--accent-strong);
  }
</style>
