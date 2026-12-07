<script lang="ts" module>
  /** What one series had of a column or a cell, as a tip lists it. */
  export type CostLine = { name: string; color: string; value: string };
</script>

<script lang="ts">
  // What the pointer, a finger or the keyboard is on in one of the cost report's charts. It lies
  // beside that place, on the side with room, and takes no pointer itself. Assistive technology
  // reads the same from the chart's own value.
  let {
    title,
    value,
    note,
    lines = [],
    x,
    y = 0,
    room,
    depth,
  }: {
    title: string;
    value: string;
    note?: string;
    lines?: CostLine[];
    /** Where it points, within a chart this wide and, where it lies lower, this deep. */
    x: number;
    y?: number;
    room: number;
    depth?: number;
  } = $props();
  // Clear of the column, the cell or the amount it is about.
  const GAP = 24;
  let width = $state(0);
  let height = $state(0);
  // It ends with the chart, so it never makes the page longer.
  const down = $derived(depth === undefined ? y : Math.min(y, depth - height));
  const left = $derived(
    x + GAP + width <= room
      ? x + GAP
      : x - GAP - width >= 0
        ? x - GAP - width
        : Math.max(0, Math.min(room - width, x - width / 2)),
  );
</script>

<div
  class="tip"
  bind:offsetWidth={width}
  bind:offsetHeight={height}
  style:transform={`translate(${left}px, ${down}px)`}
  aria-hidden="true"
>
  <span class="title">{title}</span>
  <span class="amount"
    ><strong>{value}</strong>{#if note}<span class="title">{note}</span>{/if}</span
  >
  {#if lines.length}
    <ul>
      {#each lines as line, index (index)}
        <li>
          <span class="dot" style:background={line.color}></span><span class="name"
            >{line.name}</span
          ><span class="value">{line.value}</span>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .tip {
    position: absolute;
    top: 0;
    left: 0;
    z-index: 2;
    display: grid;
    gap: 2px;
    box-sizing: border-box;
    width: max-content;
    min-width: calc(132px * var(--text-scale));
    max-width: min(260px * var(--text-scale), 100%);
    padding: 8px 11px 9px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    background: var(--surface-overlay);
    box-shadow: var(--shadow-lg);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    line-height: var(--leading-snug);
    pointer-events: none;
  }
  .title {
    color: var(--text-muted);
  }
  .amount {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  strong {
    color: var(--text);
    font-size: var(--text-lg);
    font-weight: 600;
    letter-spacing: var(--tracking-tight);
    line-height: var(--leading-tight);
  }
  ul {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: 3px 7px;
    align-items: center;
    margin: 6px 0 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
    align-items: center;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 2px;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .value {
    padding-inline-start: 8px;
    color: var(--text);
    font-variant-numeric: tabular-nums;
    text-align: end;
  }
</style>
