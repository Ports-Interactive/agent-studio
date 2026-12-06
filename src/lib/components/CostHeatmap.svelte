<script lang="ts">
  import { hourSpan, normalTicks, weekdayLabel } from '$lib/cost-report';
  import CostTip, { type CostLine } from './CostTip.svelte';
  // The hours of the week, Monday first, each as deep as what it holds, with each day's amount at
  // its end, or in two hues where amounts go both ways. The pointer, a finger or the arrow keys pick
  // an hour, and a tip says what it holds. Its hours lie under those of the columns above it, which
  // name them.
  let {
    label,
    cells,
    days,
    text,
    short,
    note,
    lines,
    from = 0,
    both = false,
  }: {
    label: string;
    /** Seven days of 24 hours; none where too little is behind an hour to tell. */
    cells: (number | null)[][];
    days: (number | null)[];
    /** An amount whole, and where there is little room. */
    text: (value: number | null) => string;
    short: (value: number | null) => string;
    /** Other words for an hour, and what it was made of, read when it is picked. */
    note: (day: number, hour: number) => string | undefined;
    lines: (day: number, hour: number) => CostLine[];
    /** The amount of the palest hour: nothing, or the lowest of a rate. */
    from?: number;
    /** Whether amounts go both ways, so that nothing is an amount too and the middle of them. */
    both?: boolean;
  } = $props();
  const id = $props.id();
  const most = $derived(
    both
      ? normalTicks(cells.flat()).at(-1)!
      : Math.max(0, ...cells.flat().map((value) => value ?? 0)),
  );
  const least = $derived(both ? -most : from);
  const holds = (value: number | null) => value != null && (both || value > 0);
  // The palest hour still shows beside one without any.
  const PALE = 14;
  function shade(value: number) {
    if (both)
      return `color-mix(in oklab, var(--chart-${value < 0 ? 'less' : 'more'}) ${Math.round((100 * Math.abs(value)) / most)}%, var(--chart-even))`;
    const depth = most > least ? (value - least) / (most - least) : 1;
    return `color-mix(in oklab, var(--chart-one) ${Math.round(PALE + (100 - PALE) * depth)}%, var(--surface-1))`;
  }

  let heat: HTMLElement;
  let width = $state(0);
  let height = $state(0);
  let picked = $state<{ day: number; hour: number }>();
  const place = $derived.by(() => {
    const cell = picked && document.getElementById(`${id}-${picked.day}-${picked.hour}`);
    return cell && { x: cell.offsetLeft + cell.offsetWidth / 2, y: cell.offsetTop };
  });
  const title = (day: number, hour: number) => `${weekdayLabel(day, 'long')}, ${hourSpan(hour)}`;
  function point(event: PointerEvent) {
    const cell = document
      .elementFromPoint(event.clientX, event.clientY)
      ?.closest<HTMLElement>('[data-hour]');
    if (cell && heat.contains(cell))
      picked = { day: Number(cell.dataset.day), hour: Number(cell.dataset.hour) };
  }
  function step(event: KeyboardEvent) {
    const { day, hour } = picked ?? { day: 0, hour: 0 };
    const next = {
      ArrowLeft: { day, hour: Math.max(0, hour - 1) },
      ArrowRight: { day, hour: Math.min(23, hour + 1) },
      ArrowUp: { day: Math.max(0, day - 1), hour },
      ArrowDown: { day: Math.min(6, day + 1), hour },
      Home: { day, hour: 0 },
      End: { day, hour: 23 },
    }[event.key];
    if (next) picked = picked ? next : { day, hour };
    else if (event.key === 'Escape' && picked) picked = undefined;
    else return;
    event.preventDefault();
  }
</script>

<!-- A finger's pick stays until it goes elsewhere. -->
<svelte:window
  onpointerdown={(event) => {
    if (picked && !heat.contains(event.target as Node)) picked = undefined;
  }}
/>

<div
  class="heat"
  bind:this={heat}
  bind:clientWidth={width}
  bind:clientHeight={height}
  role="grid"
  tabindex="0"
  aria-label={label}
  aria-activedescendant={picked && `${id}-${picked.day}-${picked.hour}`}
  onkeydown={step}
  onblur={() => (picked = undefined)}
  onpointerdown={point}
  onpointermove={point}
  onpointerleave={(event) => {
    if (event.pointerType === 'mouse') picked = undefined;
  }}
>
  {#each cells as row, day (day)}
    <div class="day" role="row">
      <span
        class="name"
        role="rowheader"
        aria-label={`${weekdayLabel(day, 'long')} ${text(days[day])}`}>{weekdayLabel(day)}</span
      >
      {#each row as value, hour (hour)}
        <span
          class="cell"
          class:active={picked?.day === day && picked.hour === hour}
          id={`${id}-${day}-${hour}`}
          role="gridcell"
          aria-label={`${title(day, hour)}: ${value == null ? 'not known' : text(value)}`}
          data-day={day}
          data-hour={hour}
          style:background-color={holds(value) ? shade(value!) : undefined}
        ></span>
      {/each}
      <span class="sum" aria-hidden="true">{short(days[day])}</span>
    </div>
  {/each}
  {#if picked && place}
    <CostTip
      title={title(picked.day, picked.hour)}
      value={text(cells[picked.day][picked.hour])}
      note={note(picked.day, picked.hour)}
      lines={cells[picked.day][picked.hour] ? lines(picked.day, picked.hour) : []}
      x={place.x}
      y={place.y}
      room={width}
      depth={height}
    />
  {/if}
</div>
{#if cells.some((row) => row.some(holds))}
  <div class="scale" aria-hidden="true">
    <span>{text(least)}</span>
    {#each [0, 1, 2, 3, 4] as step (step)}<i
        style:background-color={shade(least + ((most - least) * step) / 4)}
      ></i>{/each}
    <span>{text(most)}</span>
  </div>
{/if}

<style>
  .heat {
    position: relative;
    display: grid;
    grid-template-columns: var(--chart-gutter) repeat(24, minmax(0, 1fr)) var(--chart-end, 0px);
    gap: 2px 0;
    /* Clear of the focus ring around the columns above. */
    margin-top: 4px;
    border-radius: var(--radius-sm);
    touch-action: pan-y;
    user-select: none;
  }
  .day {
    display: contents;
  }
  .name,
  .sum {
    align-self: center;
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
    line-height: 1.3;
    white-space: nowrap;
  }
  .sum {
    color: var(--text-secondary);
    text-align: end;
  }
  .cell {
    height: calc(22px * var(--control-scale));
    /* Each hour has the width of its column above, less a line of the card on both sides. */
    margin-inline: 1px;
    border-radius: 3px;
    background: var(--surface-2);
  }
  .cell.active {
    outline: 2px solid var(--text);
    outline-offset: -1px;
  }
  .scale {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 2px;
    margin: 10px var(--chart-end, 0px) 0 0;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }
  .scale > i {
    width: 18px;
    height: 10px;
    border-radius: 2px;
  }
  .scale > span:first-child {
    margin-inline-end: 6px;
  }
  .scale > span:last-child {
    margin-inline-start: 6px;
  }
</style>
