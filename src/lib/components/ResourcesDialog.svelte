<script lang="ts">
  // The details of the sidebar's CPU, memory and GPU tracker (src/lib/resource-usage.ts): the last
  // ten minutes of each, Agent Studio's part under the rest, who uses what, and the GPUs.
  import { onMount } from 'svelte';
  import { ChevronRight, MessageSquare, X } from '@lucide/svelte';
  import { closeOnBackdrop } from '$lib/dialog-backdrop';
  import {
    byColumn,
    chartPaths,
    engineName,
    memoryText,
    otherUse,
    ownerChat,
    ownerId,
    ownerName,
    percentText,
    type ResourceColumn,
    type ResourceOwner,
    type ResourcePoint,
    type ResourceProgram,
  } from '$lib/resource-usage';
  import type { ResourceWatch } from '$lib/resource-watch.svelte';

  let {
    resources,
    title,
    open,
    close,
  }: {
    resources: ResourceWatch;
    /** A chat's, a workflow's or a screen's name, by the id its work runs under. */
    title: (id: string) => string;
    /** Opens a chat. */
    open: (conversationId: string) => void;
    close: () => void;
  } = $props();
  let dialog: HTMLDialogElement;
  let closeButton: HTMLButtonElement;

  // Programs an owner shows before Show all.
  const FIRST = 8;

  onMount(() => {
    const previous = document.activeElement;
    dialog.showModal();
    closeButton.focus();
    const release = closeOnBackdrop(dialog, () => close());
    const detailed = resources.detail();
    return () => {
      detailed();
      release();
      dialog.close();
      if (previous instanceof HTMLElement && previous.isConnected) previous.focus();
    };
  });

  const usage = $derived(resources.current);
  const history = $derived(resources.history);
  const details = $derived(usage?.details);
  const withGpu = $derived(!!usage?.gpu);
  let sort = $state<ResourceColumn>('cpu');
  let expanded = $state<string[]>([]);
  let showingAll = $state<string[]>([]);

  const toggle = (id: string) =>
    (expanded = expanded.includes(id) ? expanded.filter((e) => e !== id) : [...expanded, id]);

  const name = (owner: ResourceOwner) => ownerName(owner.owner, title);
  const groups = $derived(
    details
      ? [
          {
            id: 'studio',
            name: 'Agent Studio',
            owners: byColumn(
              details.owners.filter((o) => o.studio),
              sort,
              name,
            ),
          },
          {
            id: 'others',
            name: 'Everything else',
            owners: byColumn(
              details.owners.filter((o) => !o.studio),
              sort,
              name,
            ),
          },
        ]
      : [],
  );

  const columns = $derived<{ key: ResourceColumn; name: string }[]>([
    { key: 'cpu', name: 'CPU' },
    { key: 'memory', name: 'Memory' },
    ...(withGpu
      ? [
          { key: 'gpu' as const, name: 'GPU' },
          { key: 'gpuMemory' as const, name: 'GPU memory' },
        ]
      : []),
  ]);

  const value = (row: ResourceOwner | ResourceProgram, column: ResourceColumn) =>
    column === 'cpu'
      ? percentText(row.cpu)
      : column === 'memory'
        ? memoryText(row.memory)
        : column === 'gpu'
          ? percentText(row.gpu ?? 0)
          : memoryText(row.gpuMemory ?? 0);

  // Each kind of resource as its tile shows it: the whole, Agent Studio's part, the rest, and its
  // chart, each as fractions of the whole.
  type Tile = {
    kind: 'cpu' | 'memory' | 'gpu';
    name: string;
    total: string;
    studio: string;
    other: string;
    of: (point: ResourcePoint) => [number, number] | undefined;
    most: string;
  };
  const tiles = $derived.by((): Tile[] => {
    if (!usage) return [];
    const other = otherUse(usage);
    const memoryTotal = usage.memory.total || 1;
    const most = (of: (p: ResourcePoint) => number | null, text: (v: number) => string) => {
      const values = history.map(of).filter((v): v is number => v !== null);
      return values.length ? text(Math.max(...values)) : '';
    };
    const list: Tile[] = [
      {
        kind: 'cpu',
        name: 'CPU',
        total: percentText(usage.cpu.total),
        studio: percentText(usage.cpu.studio),
        other: percentText(other.cpu),
        of: (p) => [p[1] / 100, p[2] / 100],
        most: most((p) => p[1], percentText),
      },
      {
        kind: 'memory',
        name: 'Memory',
        total: `${memoryText(usage.memory.used)} of ${memoryText(usage.memory.total)}`,
        studio: memoryText(usage.memory.studio),
        other: memoryText(other.memory),
        of: (p) => [p[3] / memoryTotal, p[4] / memoryTotal],
        most: most((p) => p[3], memoryText),
      },
    ];
    if (usage.gpu)
      list.push({
        kind: 'gpu',
        name: 'GPU',
        total: percentText(usage.gpu.total),
        studio: percentText(usage.gpu.studio),
        other: percentText(other.gpu ?? 0),
        of: (p) => (p[5] === null ? undefined : [p[5] / 100, (p[6] ?? 0) / 100]),
        most: most((p) => p[5], percentText),
      });
    return list;
  });
  const CHART_WIDTH = 600;
  const paths = $derived(tiles.map((tile) => chartPaths(history, tile.of, CHART_WIDTH)));
  const adapters = $derived(details?.adapters ?? []);
</script>

{#snippet values(row: ResourceOwner | ResourceProgram)}
  {#each columns as column (column.key)}<td class:sorted={sort === column.key}
      >{value(row, column.key)}</td
    >{/each}
{/snippet}

<dialog
  class="resources-dialog"
  bind:this={dialog}
  aria-labelledby="resources-dialog-title"
  oncancel={(event) => {
    event.preventDefault();
    close();
  }}
>
  <header>
    <h2 id="resources-dialog-title">Resources</h2>
    <button
      type="button"
      class="icon-button"
      bind:this={closeButton}
      onclick={close}
      aria-label="Close resources"><X size={20} /></button
    >
  </header>
  <div class="body">
    {#if usage}
      <ul class="tiles">
        {#each tiles as tile, index (tile.kind)}
          <li class="tile" data-kind={tile.kind}>
            <div class="tile-head">
              <span class="tile-name">{tile.name}</span>
              <span class="tile-value">{tile.total}</span>
            </div>
            <svg
              class="chart"
              viewBox={`0 0 ${CHART_WIDTH} 100`}
              preserveAspectRatio="none"
              role="img"
              aria-label={tile.most
                ? `${tile.name}, last 10 minutes: at most ${tile.most}`
                : `${tile.name}, last 10 minutes`}
            >
              <path class="area rest" d={paths[index]?.total} />
              <path class="area studio" d={paths[index]?.studio} />
              <path class="line" d={paths[index]?.line} />
            </svg>
            <span class="chart-span" aria-hidden="true">10 min</span>
            <dl class="parts">
              <div>
                <dt><span class="swatch studio" aria-hidden="true"></span>Agent Studio</dt>
                <dd>{tile.studio}</dd>
              </div>
              <div>
                <dt><span class="swatch rest" aria-hidden="true"></span>Everything else</dt>
                <dd>{tile.other}</dd>
              </div>
            </dl>
          </li>
        {/each}
      </ul>

      {#if details}
        <div class="table-scroll">
          <table class="owners">
            <thead>
              <tr>
                <th scope="col" class="name-column">Name</th>
                {#each columns as column (column.key)}<th
                    scope="col"
                    class:sorted={sort === column.key}
                    aria-sort={sort === column.key ? 'descending' : 'none'}
                    ><button type="button" class="sort" onclick={() => (sort = column.key)}
                      >{column.name}</button
                    ></th
                  >{/each}
              </tr>
            </thead>
            {#each groups as group (group.id)}
              <tbody>
                <tr class="group-row">
                  <th scope="rowgroup" colspan={columns.length + 1}>{group.name}</th>
                </tr>
                {#each group.owners as owner (ownerId(owner.owner))}
                  {@const id = ownerId(owner.owner)}
                  {@const chat = ownerChat(owner.owner)}
                  {@const isOpen = expanded.includes(id)}
                  {@const programs = byColumn(owner.programs, sort, (p) => p.name)}
                  {@const all = showingAll.includes(id)}
                  <tr class="owner-row">
                    <th scope="row">
                      <span class="row-name">
                        <button
                          type="button"
                          class="expand"
                          class:open={isOpen}
                          aria-expanded={isOpen}
                          aria-label={`Programs of ${name(owner)}`}
                          disabled={!programs.length}
                          onclick={() => toggle(id)}
                          ><ChevronRight size={14} aria-hidden="true" /></button
                        >
                        <span class="owner-name" title={name(owner)}>{name(owner)}</span>
                        {#if owner.processes}<span class="count">×{owner.processes}</span>{/if}
                        {#if chat}<button
                            type="button"
                            class="icon-button open-chat"
                            title="Open chat"
                            aria-label={`Open ${name(owner)}`}
                            onclick={() => open(chat)}
                            ><MessageSquare size={13} aria-hidden="true" /></button
                          >{/if}
                      </span>
                    </th>
                    {@render values(owner)}
                  </tr>
                  {#if isOpen}
                    {#each all ? programs : programs.slice(0, FIRST) as program (`${program.name}|${program.distribution ?? ''}`)}
                      <tr class="program-row">
                        <th scope="row">
                          <span class="row-name">
                            <span class="program-name" title={program.name}
                              >{program.name}{#if program.distribution}<span class="place"
                                  >{' WSL'}</span
                                >{/if}</span
                            >
                            {#if program.processes > 1}<span class="count"
                                >×{program.processes}</span
                              >{/if}
                          </span>
                        </th>
                        {@render values(program)}
                      </tr>
                    {/each}
                    {#if owner.ended >= 0.1}
                      <tr class="program-row ended">
                        <th scope="row"><span class="row-name">Ended processes</span></th>
                        {#each columns as column (column.key)}<td class:sorted={sort === column.key}
                            >{column.key === 'cpu' ? percentText(owner.ended) : ''}</td
                          >{/each}
                      </tr>
                    {/if}
                    {#if programs.length > FIRST}
                      <tr class="program-row">
                        <td colspan={columns.length + 1}>
                          <button
                            type="button"
                            class="text-button"
                            onclick={() =>
                              (showingAll = all
                                ? showingAll.filter((e) => e !== id)
                                : [...showingAll, id])}
                            >{all ? 'Show fewer' : `Show all ${programs.length}`}</button
                          >
                        </td>
                      </tr>
                    {/if}
                  {/if}
                {/each}
              </tbody>
            {/each}
          </table>
        </div>
      {:else}
        <p class="muted">Reading…</p>
      {/if}

      {#if adapters.length}
        <section class="gpus" aria-labelledby="resources-gpus">
          <h3 id="resources-gpus">GPUs</h3>
          <ul>
            {#each adapters as adapter, index (`${index}:${adapter.name}`)}
              <li class="gpu">
                <div class="gpu-head">
                  <span class="gpu-name">{adapter.name}</span>
                  <span class="gpu-value">{percentText(adapter.utilization)}</span>
                </div>
                <div class="bar" aria-hidden="true">
                  <span
                    class="bar-part rest"
                    style:transform={`scaleX(${adapter.utilization / 100})`}
                  ></span>
                  <span
                    class="bar-part studio"
                    style:transform={`scaleX(${Math.min(adapter.studio, adapter.utilization) / 100})`}
                  ></span>
                </div>
                <dl class="facts">
                  <div>
                    <dt>Agent Studio</dt>
                    <dd>{percentText(adapter.studio)}</dd>
                  </div>
                  {#if adapter.memoryUsed !== undefined}
                    <div>
                      <dt>Memory</dt>
                      <dd>
                        {memoryText(adapter.memoryUsed)}{#if adapter.memoryTotal}{' '}of {memoryText(
                            adapter.memoryTotal,
                          )}{/if}
                      </dd>
                    </div>
                    <div>
                      <dt>Agent Studio's memory</dt>
                      <dd>{memoryText(adapter.studioMemory)}</dd>
                    </div>
                  {/if}
                  {#each adapter.engines.filter((e) => e.utilization > 0) as engine (engine.kind)}
                    <div>
                      <dt>{engineName(engine.kind)}</dt>
                      <dd>{percentText(engine.utilization)}</dd>
                    </div>
                  {/each}
                </dl>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    {:else}
      <p class="muted">Reading…</p>
    {/if}
  </div>
</dialog>

<style>
  .resources-dialog {
    width: min(880px * var(--page-scale), 100vw - 32px);
    max-height: min(92vh, 960px * var(--page-scale));
    padding: 0;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-2xl);
    background: var(--surface-overlay);
    color: var(--text-secondary);
    box-shadow: var(--shadow-xl);
    overflow: hidden;
  }
  .resources-dialog[open] {
    display: flex;
    flex-direction: column;
  }
  .resources-dialog::backdrop {
    background: var(--backdrop);
    backdrop-filter: blur(4px);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 18px 20px 12px 24px;
    border-bottom: 1px solid var(--border);
  }
  h2 {
    margin: 0;
    color: var(--text);
    font-size: var(--text-xl);
    letter-spacing: var(--tracking-tighter);
  }
  h3 {
    margin: 0;
    color: var(--text);
    font-size: var(--text-md);
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: 18px;
    padding: 18px 24px 24px;
    overflow: auto;
    font-size: var(--text-sm);
  }
  .muted {
    margin: 0;
    color: var(--text-muted);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(220px * var(--text-scale), 100%), 1fr));
    gap: 10px;
  }
  .tile {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    background: var(--surface-1);
  }
  .tile-head,
  .gpu-head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 2px 10px;
  }
  .tile-name,
  .gpu-name {
    color: var(--text);
    font-weight: 600;
  }
  .tile-value,
  .gpu-value {
    color: var(--text);
    font-size: var(--text-lg);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .chart {
    display: block;
    width: 100%;
    height: calc(64px * var(--text-scale));
    border-radius: var(--radius-sm);
    background: var(--meter-track);
  }
  .area.rest {
    fill: var(--chart-rest);
  }
  .area.studio {
    fill: var(--accent-strong);
  }
  .line {
    fill: none;
    stroke: var(--text-muted);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  .chart-span {
    margin-top: -6px;
    color: var(--text-faint);
    font-size: var(--text-2xs);
  }
  .parts,
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 14px;
    margin: 0;
  }
  .parts div,
  .facts div {
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  dt {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text-muted);
  }
  dd {
    margin: 0;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }
  .swatch {
    width: 8px;
    height: 8px;
    border-radius: 2px;
  }
  .swatch.studio,
  .bar-part.studio {
    background: var(--accent-strong);
  }
  .swatch.rest,
  .bar-part.rest {
    background: var(--chart-rest);
  }
  .table-scroll {
    overflow-x: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-variant-numeric: tabular-nums;
  }
  th,
  td {
    padding: 5px 12px;
    text-align: end;
    white-space: nowrap;
    font-weight: 400;
  }
  th:first-child,
  td:first-child {
    text-align: start;
  }
  thead th {
    padding-block: 8px;
    border-bottom: 1px solid var(--border);
    color: var(--text-muted);
  }
  .name-column {
    width: 100%;
  }
  .sort {
    padding: 2px 4px;
    margin: -2px -4px;
    border-radius: var(--radius-xs);
    color: inherit;
    font-weight: 500;
  }
  thead th.sorted,
  td.sorted {
    color: var(--text);
  }
  .group-row th {
    padding-top: 12px;
    color: var(--text);
    font-weight: 600;
  }
  tbody + tbody .group-row th {
    border-top: 1px solid var(--border);
  }
  .owner-row:hover,
  .program-row:hover {
    background: var(--hover);
  }
  .row-name {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: calc(380px * var(--text-scale));
  }
  .owner-name,
  .program-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-secondary);
  }
  .program-row th {
    padding-inline-start: calc(12px + 26px * var(--control-scale));
  }
  .program-row.ended .row-name {
    color: var(--text-muted);
  }
  .place {
    color: var(--text-muted);
  }
  .count {
    flex: none;
    color: var(--text-faint);
    font-size: var(--text-xs);
  }
  .expand {
    flex: none;
    width: calc(20px * var(--control-scale));
    height: calc(20px * var(--control-scale));
    padding: 0;
    border-radius: var(--radius-xs);
    color: var(--text-muted);
  }
  .expand:disabled {
    opacity: 0.3;
  }
  .expand :global(svg) {
    transition: transform var(--duration-fast) ease;
  }
  .expand.open :global(svg) {
    transform: rotate(90deg);
  }
  .open-chat {
    flex: none;
    width: calc(22px * var(--control-scale));
    height: calc(22px * var(--control-scale));
    color: var(--text-muted);
    opacity: 0;
  }
  .owner-row:hover .open-chat,
  .open-chat:focus-visible {
    opacity: 1;
  }
  @media (hover: none) {
    .open-chat {
      opacity: 1;
    }
  }
  .gpus {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .gpus ul {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(300px * var(--text-scale), 100%), 1fr));
    gap: 10px;
  }
  .gpu {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    background: var(--surface-1);
  }
  .bar {
    position: relative;
    height: 6px;
    border-radius: 999px;
    background: var(--meter-track);
    overflow: hidden;
  }
  .bar-part {
    position: absolute;
    inset: 0;
    transform-origin: left center;
    transition: transform var(--duration-slow) var(--ease-out);
  }
</style>
