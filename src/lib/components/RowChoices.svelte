<script lang="ts">
  import { ChevronRight } from '@lucide/svelte';
  import ChoicePicker from './ChoicePicker.svelte';
  import RowSample from './RowSample.svelte';
  import SegmentedChoice from './SegmentedChoice.svelte';
  import ToggleChoices from './ToggleChoices.svelte';
  import ValueSlider from './ValueSlider.svelte';
  import { appearance } from '$lib/appearance.svelte';
  import {
    colorOf,
    colorSets,
    colorsName,
    hueColor,
    hueNames,
    hues,
    lightsNames,
    lightsWays,
    litRange,
    marksNames,
    marksWays,
    painted,
    readsNames,
    readsWays,
    rowStates,
    rowTemplates,
    templateName,
    worksNames,
    worksWays,
    type Hue,
    type OwnRows,
    type RowColors,
    type RowState,
    type RowWays,
  } from '$lib/row-ways';
  // How the chats of the sidebar look (src/lib/row-ways.ts): whole rows to begin with, any of the
  // ways of each state at once, the light beside what ended or asks, and the color of every state.
  // `own` is what the reader made last by themselves, there to go back to from what has a name.
  let {
    ways,
    own,
    onchange,
  }: { ways: RowWays; own: OwnRows; onchange: (ways: RowWays) => void } = $props();

  const change = (more: Partial<RowWays>) => onchange({ ...ways, ...more });
  const named = <Id extends string>(ids: readonly Id[], names: Record<Id, string>) =>
    ids.map((id) => ({ id, name: names[id] }));

  /** What is chosen by a name, and what is of the reader's own by none. */
  const unnamed = { id: '', name: 'Own' };
  const templates = rowTemplates.map(({ name }) => ({ id: name, name }));
  const template = $derived(templateName(ways) ?? '');
  const sets = colorSets.map(({ name }) => ({ id: name, name }));
  const set = $derived(colorsName(ways.colors) ?? '');
  const colorChoices = hueNames.map((id) => ({ id, name: hues[id][0] }));
  const shown = (name: string): RowColors =>
    colorSets.find((each) => each.name === name)?.colors ??
    (set ? own.colors : undefined) ??
    ways.colors;
  /** Nothing shows the color of names, or of the light over them, where the rows have neither. */
  const shows = (state: RowState) =>
    state === 'name'
      ? ways.work.includes('tint') || ways.work.includes('full')
      : state !== 'sweep' || ways.work.includes('sweep');

  const from = [
    { id: 'left', name: 'Left' },
    { id: 'right', name: 'Right' },
    { id: 'both', name: 'Both' },
  ] as const;
  const side = $derived(ways.sides.length === 2 ? 'both' : ways.sides[0]);
  const base = $derived(appearance.look.base);
</script>

{#snippet dots(name: string)}{@const colors = shown(name)}<span class="dots" aria-hidden="true"
    >{#each ['work', 'done', 'asks', 'bad'] as const as state (state)}<i
        style:background={hueColor(colors[state], base)}
      ></i>{/each}</span
  >{/snippet}
{#snippet dot(hue: Hue)}<span class="dots" aria-hidden="true"
    ><i style:background={hueColor(hue, base)}></i></span
  >{/snippet}

<div class="in-sight"><RowSample /></div>
<div class="named">
  <span class="name">Template</span>
  <ChoicePicker
    label="Template"
    options={template && !own.ways ? templates : [unnamed, ...templates]}
    value={template}
    field
    onchange={(name) =>
      onchange(rowTemplates.find((each) => each.name === name)?.ways ?? own.ways ?? ways)}
  />
</div>
<div class="kind">
  <span class="name">At work</span>
  <ToggleChoices
    label="At work"
    options={named(worksWays, worksNames)}
    value={ways.work}
    onchange={(work) => change({ work })}
  />
</div>
<div class="kind">
  <span class="name">Finished</span>
  <ToggleChoices
    label="Finished"
    options={named(marksWays, marksNames)}
    value={ways.mark}
    onchange={(mark) => change({ mark })}
  />
</div>
<div class="kind">
  <span class="name">Read</span>
  <ToggleChoices
    label="Read"
    options={named(readsWays, readsNames)}
    value={ways.read}
    onchange={(read) => change({ read })}
  />
</div>
<div class="kind">
  <span class="name">Light</span>
  <ToggleChoices
    label="Light"
    options={named(lightsWays, lightsNames)}
    value={ways.light}
    onchange={(light) => change({ light })}
  />
</div>
{#if ways.light.length}
  <div class="named">
    <span class="name">From</span>
    <SegmentedChoice
      label="From"
      options={[...from]}
      value={side}
      onchange={(to) => change({ sides: to === 'both' ? ['left', 'right'] : [to] })}
    />
  </div>
  {#each [['power', 'Strength'], ['reach', 'Reach']] as const as [key, name] (key)}
    <div class="named">
      <span class="name">{name}</span>
      <ValueSlider
        label={name}
        value={ways[key]}
        least={litRange.least}
        most={litRange.most}
        step={5}
        valueText={String(ways[key])}
        onchange={(value) => change({ [key]: value })}
      />
    </div>
  {/each}
{/if}
<div class="named">
  <span class="name">Colors</span>
  <ChoicePicker
    label="Colors"
    options={set && !own.colors ? sets : [unnamed, ...sets]}
    value={set}
    field
    onchange={(name) => change({ colors: shown(name) })}
  >
    {#snippet icon()}{@render dots(set)}{/snippet}
    {#snippet optionMark(option)}{@render dots(option.id)}{/snippet}
  </ChoicePicker>
</div>
<details class="each">
  <summary><ChevronRight size={14} aria-hidden="true" />Each color</summary>
  {#each rowStates.filter(({ id }) => shows(id)) as state (state.id)}
    <div class="named">
      <span class="name">{state.name}</span>
      <ChoicePicker
        label={state.name}
        options={colorChoices}
        value={colorOf(ways.colors, state.id)}
        field
        onchange={(hue) => change({ colors: painted(ways.colors, state.id, hue as Hue) })}
      >
        {#snippet icon()}{@render dot(colorOf(ways.colors, state.id))}{/snippet}
        {#snippet optionMark(option)}{@render dot(option.id as Hue)}{/snippet}
      </ChoicePicker>
    </div>
  {/each}
</details>

<style>
  /* It stays there while one goes through the choices below it, where it leaves room for them. */
  @media (min-height: 560px) {
    .in-sight {
      position: sticky;
      top: 0;
      z-index: 1;
    }
  }
  .kind {
    display: grid;
    gap: 6px;
  }
  .named {
    display: grid;
    grid-template-columns: calc(84px * var(--text-scale)) minmax(0, 1fr);
    align-items: center;
    gap: 8px;
    min-height: var(--control-lg);
  }
  .name {
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  .dots {
    display: inline-flex;
    flex: none;
    gap: 3px;
  }
  .dots i {
    width: 9px;
    height: 9px;
    border-radius: 50%;
  }
  .each {
    display: grid;
  }
  .each summary {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-muted);
    font-size: var(--text-sm);
    font-weight: 500;
    cursor: pointer;
    list-style: none;
  }
  .each summary::-webkit-details-marker {
    display: none;
  }
  .each summary:hover {
    color: var(--text);
  }
  .each summary :global(svg) {
    transition: rotate var(--duration-fast) var(--ease-out);
  }
  .each[open] summary :global(svg) {
    rotate: 90deg;
  }
  .each .named {
    margin-top: 6px;
  }
</style>
