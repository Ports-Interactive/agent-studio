<script lang="ts">
  import { ChartColumnStacked, CircleUserRound, Clock, Cpu, X } from '@lucide/svelte';
  import type { AccountColor } from '$lib/account-colors';
  import {
    REST,
    bucketNames,
    costAccountColors,
    costBuckets,
    costChange,
    costFacts,
    costHours,
    costMark,
    costModelColors,
    costPeriod,
    costRanges,
    costRows,
    costText,
    costValue,
    dayLabel,
    fullLimit,
    hourLabel,
    hourSpan,
    hoursAgainstNormal,
    hoursText,
    inPeriod,
    normalMark,
    normalText,
    rateNote,
    seriesParts,
    tallyBy,
    tallyOf,
    timedSince,
    topSeries,
    uncountedReplies,
    type CostChoices,
    type CostFact,
    type CostFilter,
    type CostMeasure,
    type CostRow,
    type CostSeries,
    type CostSource,
    type Tally,
  } from '$lib/cost-report';
  import { providers, type ProviderId } from '$lib/domain';
  import type { Fleet } from '$lib/fleet';
  import { modelMark } from '$lib/model-marks';
  import AccountMark from './AccountMark.svelte';
  import CostColumns, { type CostColumn } from './CostColumns.svelte';
  import CostHeatmap from './CostHeatmap.svelte';
  import type { CostLine } from './CostTip.svelte';
  import ModelMark from './ModelMark.svelte';

  // What every account and model spent, and when (src/lib/cost-report.ts). The tiles choose what
  // the rest shows, dollars or points of a limit, in all or as a rate; choosing an account or a
  // model makes everything else about it.
  let {
    source,
    fleet,
    colors,
    choices = $bindable(),
  }: {
    source: CostSource;
    fleet: Pick<Fleet, 'accounts' | 'connections'>;
    colors: ReadonlyMap<string, AccountColor>;
    /** The page keeps them, so the report is as it was when it shows again. */
    choices: CostChoices;
  } = $props();
  type Split = 'account' | 'model';
  const id = $props.id();

  // Replies that run and the hour under way go on without anything new to read.
  let minute = $state(0);
  $effect(() => {
    const timer = setInterval(() => minute++, 60_000);
    return () => clearInterval(timer);
  });
  const now = $derived.by(() => {
    void source;
    void minute;
    return Date.now();
  });
  const facts = $derived(costFacts(source, now));
  const limits = $derived(facts.limits.length);

  // What is shown of them.
  const measure = $derived.by((): CostMeasure => {
    const limit = facts.limits.indexOf(choices.measure);
    return limit < 0 ? 'cost' : limit;
  });
  const { range, rate, account, model } = $derived(choices);
  const period = $derived(costPeriod(range, facts, now));
  const before = $derived(period.before);
  const shown = $derived(inPeriod(facts.facts, period, { account, model }));
  const text = (value: number | null) => costText(value, measure);
  const short = (value: number | null) => costMark(value, measure);
  const measureName = $derived(
    measure === 'cost' ? 'Estimated cost' : `${facts.limits[measure]} limit`,
  );
  const rateName = $derived(measure === 'cost' ? 'Per hour worked' : 'Per $100');
  const rateUnit = (of: CostMeasure) => (of === 'cost' ? 'per hour' : 'per $100');
  const shownName = $derived(rate ? `${measureName} ${rateName.toLowerCase()}` : measureName);
  const beforeName = $derived(
    {
      today: 'yesterday by this time',
      week: 'the 7 days before',
      month: 'the 4 weeks before',
      quarter: 'the 12 weeks before',
      all: '',
    }[range],
  );

  // Dollars, then each limit used in the period.
  const tiles = $derived.by(() => {
    const whole = tallyOf(inPeriod(facts.facts, period), limits);
    const total = tallyOf(shown, limits);
    const earlier =
      before && tallyOf(inPeriod(facts.facts, before, { account, model }), limits, before.to);
    const ever = tallyOf(
      inPeriod(facts.facts, { from: 0, to: Infinity }, { account, model }),
      limits,
    );
    const all: { key: string; name: string; measure: CostMeasure }[] = [
      { key: 'cost', name: 'Estimated cost', measure: 'cost' },
      ...facts.limits.map((label, limit) => ({
        key: label,
        name: `${label} limit`,
        measure: limit,
      })),
    ];
    return all
      .filter((tile) => tile.measure === measure || costValue(whole, tile.measure, false))
      .map((tile) => {
        const value = costValue(total, tile.measure, rate);
        const was = earlier && costValue(earlier, tile.measure, rate);
        const unit = rate ? rateUnit(tile.measure) : '';
        return {
          ...tile,
          // A limit the chosen account or model never used is none of theirs.
          value: costValue(ever, tile.measure, false) ? value : null,
          unit: value == null ? '' : unit,
          change: costChange(value, was),
          title: was
            ? [costText(was, tile.measure), unit, beforeName].filter(Boolean).join(' ')
            : undefined,
        };
      });
  });

  // Accounts and models by name and color.
  const connected = $derived(
    new Map(
      fleet.connections.flatMap((connection): [string, { name: string; provider: string }][] => {
        const owner = fleet.accounts.find((a) => a.id === connection.accountId);
        // The agents whose replies have a cost: reported, or priced from tokens (`replyWeight`).
        if (!owner || !['claude', 'codex', 'gemini'].includes(owner.provider)) return [];
        const { key, name } = source.keys(connection.id, owner.provider);
        return [[key, { name, provider: owner.provider }]];
      }),
    ),
  );
  const accountColors = $derived(costAccountColors(facts, fleet, colors));
  const modelColors = $derived(costModelColors(facts));
  const agentOf = (key: string) =>
    (facts.accounts.get(key) ?? connected.get(key))?.provider as ProviderId | undefined;
  const accountName = (key: string) => {
    const agent = agentOf(key);
    return (
      facts.accounts.get(key)?.name ||
      connected.get(key)?.name ||
      `${agent ? providers[agent].name : 'Unknown'} CLI login`
    );
  };
  // Where no mark shows the agent, a name that accounts of two agents share says whose it is.
  const sharedNames = $derived.by(() => {
    const seen = new Set<string>();
    const shared = new Set<string>();
    for (const key of new Set([...facts.accounts.keys(), ...connected.keys()])) {
      const name = accountName(key).trim().toLowerCase();
      (seen.has(name) ? shared : seen).add(name);
    }
    return shared;
  });
  const nameOf = (split: Split, key: string) => {
    if (split === 'model') return key;
    const name = accountName(key);
    const agent = agentOf(key);
    return agent && sharedNames.has(name.trim().toLowerCase())
      ? `${name} (${providers[agent].name})`
      : name;
  };
  const colorOf = (split: Split, key: string) =>
    (split === 'model' ? modelColors.get(key) : accountColors.get(key)?.color) ??
    'var(--chart-rest)';
  /** The accounts or models with the most of some facts, and the rest of them together. */
  function seriesOf(split: Split, some: readonly CostFact[], most: number): CostSeries[] {
    const { top, rest } = topSeries(tallyBy(some, limits, split), measure, most);
    const list = top.map((key) => ({ key, name: nameOf(split, key), color: colorOf(split, key) }));
    return rest ? [...list, { key: REST, name: 'Other', color: 'var(--chart-rest)' }] : list;
  }

  // Over time, in parts by account or by model: by the other one once either is chosen.
  const split = $derived<Split | undefined>(
    account ? (model ? undefined : 'model') : model ? 'account' : choices.split,
  );
  const one = $derived<CostSeries[]>([{ key: 'one', name: shownName, color: 'var(--chart-one)' }]);
  const series = $derived.by((): CostSeries[] => {
    const parts = split && !rate ? seriesOf(split, shown, 7) : [];
    return parts.length > 1 ? parts : one;
  });
  let plotWidth = $state(0);
  const cut = $derived(costBuckets(shown, period, Math.floor((plotWidth || 900) / 10)));
  const noteOf = (value: number | null, tally: Tally) =>
    rate && value != null ? rateNote(tally, measure) : undefined;
  const column = (tally: Tally, total = costValue(tally, measure, rate)) => ({
    total,
    note: noteOf(total, tally),
  });
  const columns = $derived(
    cut.buckets.map((bucket): CostColumn => {
      const { mark, title } = bucketNames(bucket, cut.unit, cut.buckets.length);
      const today = cut.unit === 'day' && bucket.start <= now && now < bucket.end;
      return {
        mark: today ? 'Today' : mark,
        title,
        ...column(tallyOf(bucket.facts, limits)),
        parts:
          split && series.length > 1
            ? seriesParts(bucket.facts, limits, measure, split, series)
            : undefined,
      };
    }),
  );

  // By account and by model, each within the other's choice.
  const rowsBy = (by: Split, within: CostFilter, always: string[]) =>
    costRows(
      tallyBy(inPeriod(facts.facts, period, within), limits, by),
      before && tallyBy(inPeriod(facts.facts, before, within), limits, by, before.to),
      limits,
      measure,
      rate,
      always,
    );
  const accountRows = $derived.by(() => {
    // A connected account that spent nothing is listed too, where it has the limit shown.
    const ever = tallyBy(facts.facts, limits, 'account');
    const listed = [...connected.keys()].filter(
      (key) => measure === 'cost' || (ever.get(key)?.points[measure] ?? 0) > 0,
    );
    return rowsBy('account', { model }, account ? [...listed, account] : listed);
  });
  const modelRows = $derived(rowsBy('model', { account }, model ? [model] : []));
  const FIRST = 8;
  let whole = $state({ account: false, model: false });
  function choose(by: Split, key: string) {
    choices[by] = choices[by] === key ? '' : key;
  }

  // By the hours of the day and of the week. Points for $100 there are told against normal: plain,
  // they would mostly say which account and model worked at that hour.
  const hours = $derived(costHours(shown, limits));
  const normal = $derived(rate && measure !== 'cost' ? hoursAgainstNormal(shown, measure) : null);
  const hoursName = $derived(normal ? `${shownName}, compared with normal,` : shownName);
  const hourText = $derived(normal ? normalText : text);
  const hourMark = $derived(normal ? normalMark : short);
  const hourColumns = $derived(
    hours.hours.map((tally, hour) => ({
      mark: hourLabel(hour),
      title: hourSpan(hour),
      ...column(tally, normal?.hours[hour]),
    })),
  );
  const amounts = (tallies: Tally[]) => tallies.map((tally) => costValue(tally, measure, rate));
  const hourCells = $derived(normal?.cells ?? hours.cells.map(amounts));
  const lowest = $derived(Math.min(...hourCells.flat().filter((value) => value != null)));
  function linesAt(hour: number, day?: number): CostLine[] {
    if (!split || rate) return [];
    const some = shown.filter((fact) => {
      const at = new Date(fact.at);
      return at.getHours() === hour && (day === undefined || (at.getDay() + 6) % 7 === day);
    });
    const list = seriesOf(split, some, 6);
    const parts = seriesParts(some, limits, measure, split, list);
    return list.map(({ name, color }, n) => ({ name, color, value: text(parts[n]) }));
  }

  // What the costs leave out.
  const missing = $derived.by(() => {
    if (measure !== 'cost') return '';
    const { running, unpriced } = uncountedReplies(facts, period, { account, model });
    const replies = (count: number) => `${count} ${count === 1 ? 'reply' : 'replies'}`;
    return [
      running && `${replies(running)} still running`,
      unpriced && `${replies(unpriced)} without a cost`,
    ]
      .filter(Boolean)
      .join(' · ');
  });
  // Why a chart of dollars an hour has nothing before that day.
  const since = $derived(rate && measure === 'cost' ? timedSince(facts, shown) : null);
  const shareText = (share: number | null) =>
    share == null ? '' : share > 0 && share < 0.005 ? '<1%' : `${Math.round(share * 100)}%`;
  // Beside an amount, its share of them all; beside a rate, what it was read from.
  const aside = $derived(!rate ? 'Share' : measure === 'cost' ? 'Hours' : 'Full limit');
  function asideOf(row: CostRow) {
    if (!rate) return shareText(row.share);
    if (measure === 'cost') return row.tally.hours ? hoursText(row.tally.hours) : '';
    return row.value == null ? '' : costText(fullLimit(row.tally, measure), 'cost');
  }
</script>

{#snippet toggles(name: string, options: { label: string; on: boolean; pick: () => void }[])}
  <div class="toggles" role="group" aria-label={name}>
    {#each options as option (option.label)}
      <button type="button" aria-pressed={option.on} onclick={option.pick}>{option.label}</button>
    {/each}
  </div>
{/snippet}

{#snippet mark(by: Split, key: string)}
  {@const agent = by === 'account' ? agentOf(key) : undefined}
  {#if by === 'account'}<AccountMark
      size="chip"
      glyph={agent ? providers[agent].mark : ''}
      color={colorOf('account', key)}
    />{:else}<ModelMark
      variant="chip"
      mark={modelMark((facts.models.get(key)?.provider ?? 'claude') as ProviderId, key)}
    />{/if}
{/snippet}

{#snippet list(by: Split, rows: CostRow[])}
  {@const chosen = choices[by]}
  {@const most = Math.max(0, ...rows.map((row) => row.value ?? 0))}
  {@const heading = `${id}-${by}`}
  {@const compared = rows.some((row) => row.change)}
  <section class="card" aria-labelledby={heading}>
    <div class="rows" class:compared>
      <div class="row head">
        <h2 id={heading}>
          {#if by === 'account'}<CircleUserRound size={14} aria-hidden="true" />By account{:else}<Cpu
              size={14}
              aria-hidden="true"
            />By model{/if}
        </h2>
        <span class="value"
          >{rate
            ? measure === 'cost'
              ? 'Per hour'
              : 'Per $100'
            : measure === 'cost'
              ? 'Cost'
              : 'Used'}</span
        >
        <span
          class="aside"
          title={rate && measure !== 'cost' ? `Cost of 100% of the ${measureName}` : undefined}
          >{aside}</span
        >
        {#if compared}<span class="change" title={`Compared with ${beforeName}`}>Change</span>{/if}
      </div>
      {#each whole[by] ? rows : rows.slice(0, FIRST) as row (row.key)}
        {@const name = nameOf(by, row.key)}
        <button
          type="button"
          class="row"
          class:other={chosen && chosen !== row.key}
          class:none={!row.value}
          aria-pressed={chosen === row.key}
          aria-label={[
            `${name}: ${row.value == null ? 'not known' : text(row.value)}`,
            asideOf(row) && `${aside.toLowerCase()} ${asideOf(row)}`,
            row.change && `change ${row.change}`,
          ]
            .filter(Boolean)
            .join(', ')}
          onclick={() => choose(by, row.key)}
        >
          <span class="name"
            >{@render mark(by, row.key)}<span class="label" title={name}
              >{by === 'account' ? accountName(row.key) : row.key}</span
            ></span
          >
          <span class="track"
            >{#if row.value}<span
                style:width={`${(row.value / most) * 100}%`}
                style:background-color={colorOf(by, row.key)}
              ></span>{/if}</span
          >
          <span class="value">{text(row.value)}</span>
          <span class="aside">{asideOf(row)}</span>
          {#if compared}<span class="change">{row.change}</span>{/if}
        </button>
      {:else}
        <p class="empty">None.</p>
      {/each}
    </div>
    {#if rows.length > FIRST}
      <button
        type="button"
        class="show-more"
        aria-expanded={whole[by]}
        onclick={() => (whole[by] = !whole[by])}
        >{whole[by] ? 'Show fewer' : `Show all ${rows.length}`}</button
      >
    {/if}
  </section>
{/snippet}

<div class="page-scroll">
  <div class="page-content cost-page">
    <!-- The window's title names the page. -->
    <h1 class="page-name">Cost report</h1>
    {#if !facts.facts.length}
      <p class="empty">No costs yet.</p>
    {:else}
      <div class="filters">
        {@render toggles(
          'Period',
          costRanges.map(({ id: choice, name }) => ({
            label: name,
            on: range === choice,
            pick: () => (choices.range = choice),
          })),
        )}
        {#each ['account', 'model'] as const as by (by)}
          {#if choices[by]}<button
              type="button"
              class="chip"
              aria-label={`Show every ${by}, not only ${nameOf(by, choices[by])}`}
              onclick={() => (choices[by] = '')}
              >{@render mark(by, choices[by])}<span>{nameOf(by, choices[by])}</span><X
                size={13}
                aria-hidden="true"
              /></button
            >{/if}
        {/each}
        <span class="end"
          >{@render toggles('Amounts', [
            { label: 'Total', on: !rate, pick: () => (choices.rate = false) },
            { label: rateName, on: rate, pick: () => (choices.rate = true) },
          ])}</span
        >
      </div>

      <div class="tiles" role="group" aria-label="Measure">
        {#each tiles as tile (tile.key)}
          <button
            type="button"
            class="tile"
            aria-pressed={tile.measure === measure}
            title={tile.title}
            onclick={() => (choices.measure = tile.key)}
          >
            <span class="tile-name">{tile.name}</span>
            <span class="tile-value"
              ><strong>{costText(tile.value, tile.measure)}</strong>{#if tile.unit}<span
                  class="change">{tile.unit}</span
                >{/if}{#if tile.change}<span class="change">{tile.change}</span>{/if}</span
            >
          </button>
        {/each}
      </div>

      <section class="card" aria-labelledby={`${id}-time`}>
        <div class="card-heading">
          <h2 id={`${id}-time`}>
            <ChartColumnStacked size={14} aria-hidden="true" />By {cut.unit}
          </h2>
          {#if !account && !model && !rate}{@render toggles('Parts', [
              {
                label: 'Accounts',
                on: choices.split === 'account',
                pick: () => (choices.split = 'account'),
              },
              {
                label: 'Models',
                on: choices.split === 'model',
                pick: () => (choices.split = 'model'),
              },
            ])}{/if}
        </div>
        {#key `${range} ${choices.measure} ${rate} ${account} ${model} ${choices.split}`}
          <CostColumns
            label={`${shownName} by ${cut.unit}`}
            {columns}
            {series}
            {text}
            {short}
            anchor={cut.unit === 'hour' ? 'start' : 'end'}
            bind:width={plotWidth}
          />
        {/key}
        {#if series.length > 1}
          <ul class="legend">
            {#each series as item (item.key)}
              <li><span class="dot" style:background-color={item.color}></span>{item.name}</li>
            {/each}
          </ul>
        {:else if since != null}
          <p class="note since">
            {since < Infinity
              ? `Hours worked known since ${dayLabel(since)}`
              : 'Hours worked not known'}
          </p>
        {/if}
      </section>

      <div class="pair">
        {@render list('account', accountRows)}
        {@render list('model', modelRows)}
      </div>

      {#if range !== 'today'}
        <section class="card hours" aria-labelledby={`${id}-hours`}>
          <div class="card-heading">
            <h2 id={`${id}-hours`}><Clock size={14} aria-hidden="true" />By hour of the day</h2>
            {#if normal}<p class="note">
                Compared with what each account and model normally takes
              </p>{/if}
          </div>
          {#key `${range} ${choices.measure} ${rate} ${account} ${model}`}
            <CostColumns
              label={`${hoursName} by hour of the day`}
              columns={hourColumns}
              series={one}
              text={hourText}
              short={hourMark}
              lines={(hour) => linesAt(hour)}
              height={110}
              labelled={false}
              anchor="start"
              middle={normal ? 'Normal' : undefined}
            />
          {/key}
          <CostHeatmap
            label={`${hoursName} by day of the week and hour`}
            cells={hourCells}
            days={normal?.weekdays ?? amounts(hours.weekdays)}
            text={hourText}
            short={hourMark}
            note={(day, hour) => noteOf(hourCells[day][hour], hours.cells[day][hour])}
            lines={(day, hour) => linesAt(hour, day)}
            from={rate && Number.isFinite(lowest) ? lowest : 0}
            both={!!normal}
          />
        </section>
      {/if}
      {#if missing}<p class="note">{missing}</p>{/if}
    {/if}
  </div>
</div>

<style>
  .cost-page {
    /* Room beside a chart for its axis' amounts and the heat map's days. */
    --chart-gutter: calc(46px * var(--text-scale));
    display: flex;
    flex-direction: column;
    gap: 14px;
    max-width: calc(1120px * var(--page-scale));
    padding-top: 0;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  .empty,
  .note {
    margin: 0;
    color: var(--text-muted);
  }
  .cost-page > .empty {
    padding-top: 40px;
    font-size: var(--text-base);
  }
  .note {
    font-size: var(--text-xs);
  }
  .since {
    margin: 8px 0 0 var(--chart-gutter);
  }
  h2 {
    display: flex;
    align-items: center;
    gap: 7px;
    margin: 0;
    color: var(--text);
    font-size: var(--text-base);
    font-weight: 600;
    white-space: nowrap;
  }
  h2 :global(svg) {
    color: var(--text-muted);
  }

  /* What is chosen stays in reach while the report scrolls under it. */
  .filters {
    position: sticky;
    top: 0;
    z-index: 3;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 24px 0 2px;
    background: var(--bg);
  }
  .filters > .end {
    margin-inline-start: auto;
  }
  .toggles {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 2px;
    border-radius: var(--radius-md);
    background: var(--hover);
  }
  .toggles button {
    padding: 5px 12px;
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    font-size: var(--text-sm);
    font-weight: 500;
    white-space: nowrap;
  }
  .card-heading .toggles button {
    padding: 3px 9px;
    font-size: var(--text-xs);
  }
  .toggles button[aria-pressed='true'] {
    background: var(--surface-3);
    box-shadow: var(--shadow-sm);
    color: var(--text);
  }
  .chip {
    gap: 7px;
    min-width: 0;
    max-width: calc(240px * var(--text-scale));
    height: calc(30px * var(--control-scale));
    padding: 0 9px 0 5px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    background: var(--surface-2);
    color: var(--text);
    font-size: var(--text-sm);
    font-weight: 500;
  }
  .chip:hover {
    border-color: var(--border-hover);
  }
  .chip > span:not([aria-hidden]) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip :global(svg:last-child) {
    flex: 0 0 auto;
    color: var(--text-muted);
  }

  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(150px * var(--text-scale), 100%), 1fr));
    gap: 10px;
  }
  .tile {
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
    min-width: 0;
    padding: 12px 16px 13px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface-1);
    text-align: start;
  }
  .tile:hover {
    border-color: var(--border-hover);
  }
  .tile[aria-pressed='true'] {
    border-color: var(--accent-border);
    background: var(--surface-2);
  }
  .tile-name {
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
  .tile[aria-pressed='true'] .tile-name {
    color: var(--text-secondary);
  }
  .tile-value {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 9px;
  }
  .tile strong {
    color: var(--text);
    font-size: var(--text-2xl);
    font-weight: 600;
    letter-spacing: var(--tracking-tighter);
    line-height: var(--leading-tight);
  }
  .change {
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .card {
    min-width: 0;
    padding: 14px 16px 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface-1);
  }
  .card-heading {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 2px 10px;
    min-height: calc(26px * var(--control-scale));
    margin-bottom: 6px;
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 5px 16px;
    margin: 8px 0 0 var(--chart-gutter);
    padding: 0;
    list-style: none;
  }
  .legend li {
    display: flex;
    align-items: center;
    gap: 7px;
  }
  .dot {
    flex: 0 0 auto;
    width: 10px;
    height: 10px;
    border-radius: 3px;
  }

  .pair {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(400px * var(--text-scale), 100%), 1fr));
    align-items: start;
    gap: 14px;
  }
  /* One grid for a card's rows, so names, bars and numbers line up. */
  .rows {
    display: grid;
    grid-template-columns: minmax(0, 4fr) minmax(40px, 4fr) auto auto;
    gap: 1px 12px;
    align-items: center;
  }
  .rows.compared {
    grid-template-columns: minmax(0, 4fr) minmax(40px, 4fr) auto auto auto;
  }
  .row {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
    align-items: center;
    min-height: calc(34px * var(--control-scale));
    margin: 0 -8px;
    padding: 3px 8px;
    border-radius: var(--radius-sm);
    text-align: start;
  }
  .row.head {
    min-height: calc(26px * var(--control-scale));
    margin-bottom: 4px;
  }
  .head h2 {
    grid-column: 1 / 3;
  }
  .head > span {
    color: var(--text-muted);
    font-size: var(--text-xs);
  }
  button.row:hover {
    background: var(--hover);
  }
  button.row[aria-pressed='true'] {
    background: var(--selected);
  }
  .row.other {
    opacity: 0.5;
  }
  .row.other:hover {
    opacity: 0.85;
  }
  .name {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    color: var(--text);
  }
  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .none :is(.label, .value) {
    color: var(--text-muted);
  }
  .track {
    display: block;
    height: 8px;
    border-radius: 0 4px 4px 0;
    background: var(--meter-track);
    overflow: hidden;
  }
  .track > span {
    display: block;
    min-width: 2px;
    height: 100%;
    border-radius: inherit;
  }
  .value,
  .aside,
  .row .change {
    font-variant-numeric: tabular-nums;
    text-align: end;
    white-space: nowrap;
  }
  .value {
    color: var(--text);
  }
  .aside {
    color: var(--text-muted);
  }
  .row .change {
    min-width: calc(44px * var(--text-scale));
  }
  .rows > .empty {
    grid-column: 1 / -1;
  }
  .show-more {
    margin-top: 10px;
    padding: 5px 10px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 500;
  }
  .show-more:hover {
    border-color: var(--border-hover);
  }

  .hours {
    --chart-end: calc(58px * var(--text-scale));
  }
  @media (max-width: 1190px) {
    .cost-page {
      padding-inline: 28px;
    }
  }
  @media (max-width: 650px) {
    .cost-page {
      padding-inline: 14px;
    }
    .filters {
      position: static;
      padding-top: 16px;
    }
    .filters > .end {
      margin-inline-start: 0;
    }
    .tiles {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .card {
      padding-inline: 12px;
    }
    .hours {
      --chart-end: 0px;
    }
    /* A row's bar goes under its name, the numbers beside the name. */
    .rows {
      grid-template-columns: minmax(0, 1fr) auto auto;
    }
    .rows.compared {
      grid-template-columns: minmax(0, 1fr) auto auto auto;
    }
    .head h2 {
      grid-column: 1;
    }
    .row {
      row-gap: 5px;
      padding-block: 6px;
    }
    .track {
      grid-row: 2;
      grid-column: 1 / -1;
      height: 6px;
    }
  }
</style>
