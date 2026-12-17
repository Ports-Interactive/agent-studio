<script lang="ts">
  // This computer's CPU, memory and GPU at the foot of the sidebar (src/lib/resource-usage.ts), as
  // Settings → Appearance chooses (`resourceMeters`): a row of bars of their own with names and
  // values (`bars`), three slim level meters among the footer's buttons (`compact`; stacked bars
  // would read as a menu), or a button alone (`button`). Each bar is the computer's use, Agent
  // Studio's part of it in the accent and the rest in gray. A press opens the details.
  import { Cpu } from '@lucide/svelte';
  import { resourceMeters, type ResourceUsage } from '$lib/resource-usage';

  let {
    usage,
    variant = 'bars',
    open,
  }: {
    usage: ResourceUsage;
    variant?: 'bars' | 'compact' | 'button';
    open: () => void;
  } = $props();
  const meters = $derived(resourceMeters(usage));
  const text = $derived(meters.map((m) => m.text));
  // Compact meters fill upwards.
  const scale = (share: number) =>
    variant === 'compact' ? `scaleY(${share})` : `scaleX(${share})`;
</script>

{#if variant === 'button'}
  <button
    type="button"
    class="icon-button resource-button"
    title={text.join('\n')}
    aria-label="Resources"
    aria-haspopup="dialog"
    onclick={open}><Cpu size={17} aria-hidden="true" /></button
  >
{:else}
  <button
    type="button"
    class={variant === 'compact' ? 'resource-compact' : 'resource-tracker'}
    title={text.join('\n')}
    aria-label={`Resources: ${text.join('; ')}`}
    aria-haspopup="dialog"
    style:--meters={meters.length}
    onclick={open}
  >
    {#each meters as meter (meter.kind)}
      <span class="meter" data-kind={meter.kind} aria-hidden="true">
        {#if variant === 'bars'}<span class="meter-head">
            <span class="meter-name">{meter.name}</span>
            <span class="meter-value">{meter.value}</span>
          </span>{/if}
        <span class="meter-track">
          <span class="meter-part rest" style:transform={scale(meter.total)}></span>
          <span class="meter-part studio" style:transform={scale(meter.studio)}></span>
        </span>
      </span>
    {/each}
  </button>
{/if}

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
  /* Among the footer's buttons, as large as one of them: CPU, memory and GPU side by side. */
  .resource-compact {
    flex: 1 1 calc(28px * var(--control-scale));
    display: flex;
    align-items: center;
    justify-content: center;
    gap: calc(3px * var(--control-scale));
    min-width: 0;
    max-width: calc(34px * var(--control-scale));
    height: calc(34px * var(--control-scale));
    padding: 0;
    border-radius: var(--radius-sm);
  }
  .resource-compact .meter {
    flex: none;
    width: calc(4px * var(--control-scale));
    height: calc(16px * var(--control-scale));
  }
  .resource-tracker:hover,
  .resource-compact:hover {
    background: var(--hover);
  }
  @media (prefers-reduced-motion: no-preference) {
    .resource-compact:active {
      scale: 0.93;
    }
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
  .resource-compact .meter-track {
    height: 100%;
    border-radius: 2px;
  }
  .resource-compact .meter-part {
    transform-origin: center bottom;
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
