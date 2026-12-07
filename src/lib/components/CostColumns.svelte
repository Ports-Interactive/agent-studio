<script lang="ts" module>
  export type CostColumn = {
    /** Its name under it, where there is room, and whole. */
    mark: string;
    title: string;
    /** None when too little is behind it to tell. */
    total: number | null;
    /** What each series had of it, in their order; one series has the total. */
    parts?: number[];
    /** Other words for it: what a rate was read from. */
    note?: string;
  };
</script>

<script lang="ts">
  import { appearance } from '$lib/appearance.svelte';
  import { REST, axisTicks, normalTicks, type CostSeries } from '$lib/cost-report';
  import CostTip, { type CostLine } from './CostTip.svelte';
  // Columns from one baseline, stacked by series when there are several, or above and below it
  // where amounts go both ways. The pointer, a finger or the arrow keys pick a column, and a tip
  // beside it says what it holds.
  let {
    label,
    columns,
    series,
    text,
    short,
    lines,
    height = 190,
    labelled = true,
    anchor = 'end',
    middle,
    width = $bindable(0),
  }: {
    label: string;
    columns: CostColumn[];
    series: CostSeries[];
    /** An amount whole, and as the axis writes it. */
    text: (value: number | null) => string;
    short: (value: number | null) => string;
    /** What a column of one series was made of, read when it is picked. */
    lines?: (index: number) => CostLine[];
    height?: number;
    /** Whether the columns carry their amounts where they fit. */
    labelled?: boolean;
    /** Which end keeps its name when there is no room for all. */
    anchor?: 'start' | 'end';
    /** What the baseline is called where one series' amounts go both ways from it. */
    middle?: string;
    /** How wide the columns are together. */
    width?: number;
  } = $props();

  const highest = $derived(Math.max(0, ...columns.map((column) => column.total ?? 0)));
  const ticks = $derived(
    middle ? normalTicks(columns.map((column) => column.total)) : axisTicks(highest),
  );
  const top = $derived(ticks[ticks.length - 1] || 1);
  // The baseline's height, and an amount's from there.
  const base = $derived(middle ? height / 2 : 0);
  const pixels = (value: number) => (value / top) * (height - base);
  const slot = $derived(width / Math.max(1, columns.length));
  // As many names under the columns as fit, a letter taking 6px at the usual text size, counted
  // from the end the chart is read from.
  const every = $derived(
    Math.max(
      1,
      Math.ceil(
        (Math.max(0, ...columns.map((column) => column.mark.length)) * 6 * appearance.textScale +
          12) /
          (slot || 1),
      ),
    ),
  );
  const named = (index: number) =>
    (anchor === 'end' ? columns.length - 1 - index : index) % every === 0;
  // Amounts above the columns: each one's where it fits, else the highest's alone.
  const roomy = $derived(slot >= 52 * appearance.textScale);
  const peak = $derived(columns.findIndex((column) => column.total === highest));

  let chart: HTMLElement;
  let plot = $state<HTMLElement>();
  let picked = $state<number>();
  const active = $derived(picked !== undefined && picked < columns.length ? picked : undefined);
  // The series with the most of a column first, and the rest of them last.
  const linesOf = (index: number): CostLine[] =>
    series.length > 1
      ? series
          .map((item, n) => ({ ...item, amount: columns[index].parts?.[n] ?? 0 }))
          .filter((item) => item.amount > 0)
          .sort((a, b) => Number(a.key === REST) - Number(b.key === REST) || b.amount - a.amount)
          .map(({ name, color, amount }) => ({ name, color, value: text(amount) }))
      : columns[index].total
        ? (lines?.(index) ?? [])
        : [];
  const told = (index: number) => {
    const column = columns[index];
    return [
      `${column.title}: ${column.total == null ? 'not known' : text(column.total)}`,
      column.note,
      ...linesOf(index).map((line) => `${line.name} ${line.value}`),
    ]
      .filter(Boolean)
      .join(', ');
  };
  function point(event: PointerEvent) {
    if (!plot) return;
    const box = plot.getBoundingClientRect();
    const index = Math.floor(((event.clientX - box.left) / box.width) * columns.length);
    picked = Math.min(Math.max(index, 0), columns.length - 1);
  }
  function step(event: KeyboardEvent) {
    const last = columns.length - 1;
    const from = active ?? last + 1;
    const next = {
      ArrowLeft: Math.max(0, from - 1),
      ArrowDown: Math.max(0, from - 1),
      ArrowRight: Math.min(last, from + 1),
      ArrowUp: Math.min(last, from + 1),
      Home: 0,
      End: last,
    }[event.key];
    if (next !== undefined) picked = next;
    else if (event.key === 'Escape' && active !== undefined) picked = undefined;
    else return;
    event.preventDefault();
  }
</script>

<!-- A finger's pick stays until it goes elsewhere. -->
<svelte:window
  onpointerdown={(event) => {
    if (active !== undefined && !chart.contains(event.target as Node)) picked = undefined;
  }}
/>

<div
  class="chart"
  bind:this={chart}
  role="slider"
  tabindex="0"
  aria-label={label}
  aria-orientation="horizontal"
  aria-valuemin={1}
  aria-valuemax={columns.length}
  aria-valuenow={(active ?? columns.length - 1) + 1}
  aria-valuetext={columns.length ? told(active ?? columns.length - 1) : ''}
  style:--plot-height={`${height}px`}
  onkeydown={step}
  onblur={() => (picked = undefined)}
  onpointerdown={point}
  onpointermove={point}
  onpointerleave={(event) => {
    if (event.pointerType === 'mouse') picked = undefined;
  }}
>
  <div class="frame">
    {#each ticks as tick (tick)}
      <span class="line" class:base={tick === 0} style:bottom={`${base + pixels(tick)}px`}
        ><span class="tick">{tick === 0 && middle ? middle : short(tick)}</span></span
      >
    {/each}
    <div class="plot" bind:this={plot} bind:clientWidth={width}>
      {#each columns as column, index (index)}
        {@const tall = pixels(column.total ?? 0)}
        <span class="slot" class:active={index === active}>
          {#if middle && column.total}
            {@const below = column.total < 0}
            {@const long = Math.max(Math.abs(tall), 1.5)}
            <span
              class="stack"
              class:below
              style:height={`${long}px`}
              style:margin-bottom={`${below ? base - long : base}px`}
              style:background-color={below ? 'var(--chart-less)' : 'var(--chart-more)'}
            ></span>
          {:else if column.total}
            <span class="stack" style:height={`${Math.max(tall, 1.5)}px`}>
              {#each series as item, n (item.key)}
                {@const part = series.length > 1 ? pixels(column.parts?.[n] ?? 0) : tall}
                {#if part > 0}<span
                    class:apart={part > 5 && part < tall - 0.5}
                    style:height={`${part}px`}
                    style:background-color={item.color}
                  ></span>{/if}
              {/each}
            </span>
            {#if labelled && (roomy || index === peak)}<span
                class="amount"
                style:bottom={`${tall}px`}>{short(column.total)}</span
              >{/if}
          {/if}
        </span>
      {/each}
    </div>
    {#if active !== undefined}
      <span class="tip-place"
        ><CostTip
          title={columns[active].title}
          value={text(columns[active].total)}
          note={columns[active].note}
          lines={linesOf(active)}
          x={(active + 0.5) * slot}
          room={width}
        /></span
      >
    {/if}
  </div>
  <div class="marks" aria-hidden="true">
    {#each columns as column, index (index)}
      <span class:active={index === active}
        >{#if named(index)}<span>{column.mark}</span>{/if}</span
      >
    {/each}
  </div>
</div>

<style>
  .chart {
    position: relative;
    border-radius: var(--radius-sm);
    touch-action: pan-y;
    user-select: none;
  }
  .frame {
    position: relative;
    /* With room for the amount above the highest column. */
    height: calc(var(--plot-height) + 20px * var(--text-scale));
    margin-inline: var(--chart-gutter) var(--chart-end, 0px);
  }
  .line {
    position: absolute;
    inset-inline: 0;
    height: 0;
    border-top: 1px solid var(--border);
  }
  .line.base {
    border-color: var(--border-hover);
    z-index: 1;
  }
  .tick {
    position: absolute;
    right: 100%;
    top: -0.75em;
    padding-right: 10px;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
    line-height: 1.5;
    white-space: nowrap;
  }
  .plot {
    position: absolute;
    inset: calc(20px * var(--text-scale)) 0 0;
    display: flex;
  }
  .slot {
    position: relative;
    display: flex;
    flex: 1 1 0;
    align-items: flex-end;
    justify-content: center;
    min-width: 0;
    border-radius: var(--radius-xs) var(--radius-xs) 0 0;
  }
  .slot.active {
    background: var(--hover);
  }
  .stack {
    display: flex;
    flex-direction: column-reverse;
    width: clamp(2px, 72%, 24px);
    border-radius: min(4px, 25%) min(4px, 25%) 0 0;
    overflow: hidden;
  }
  .stack.below {
    border-radius: 0 0 min(4px, 25%) min(4px, 25%);
  }
  .stack > span {
    box-sizing: border-box;
    flex: 0 0 auto;
    width: 100%;
    background-clip: padding-box;
  }
  /* A line of the card between the parts of a column. */
  .stack > .apart:not(:last-child) {
    border-top: 2px solid transparent;
  }
  .amount {
    position: absolute;
    left: 50%;
    padding-bottom: 4px;
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
    line-height: 1.3;
    transform: translateX(-50%);
    white-space: nowrap;
    pointer-events: none;
  }
  .tip-place {
    position: absolute;
    inset: 0;
    z-index: 2;
    pointer-events: none;
  }
  .marks {
    display: flex;
    height: calc(22px * var(--text-scale));
    margin-inline: var(--chart-gutter) var(--chart-end, 0px);
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }
  .marks > span {
    display: flex;
    flex: 1 1 0;
    justify-content: center;
    min-width: 0;
    padding-top: 6px;
    line-height: 1.4;
    white-space: nowrap;
  }
  .marks > .active {
    color: var(--text);
  }
  @media (prefers-reduced-motion: no-preference) {
    .stack {
      transform-origin: bottom;
      animation: rise var(--duration-slow) var(--ease-out) both;
    }
    .stack.below {
      transform-origin: top;
    }
    @keyframes rise {
      from {
        transform: scaleY(0);
      }
    }
  }
</style>
