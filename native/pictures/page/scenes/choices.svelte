<script module lang="ts">
  export const measures = {
    segmented: '#segmented .segmented',
    'segmented/narrow': '#segmented button:nth-child(1)',
    'segmented/normal': '#segmented button:nth-child(2)',
    'segmented/wide': '#segmented button:nth-child(3)',
    icons: '#icons .segmented',
    'icons/dark': '#icons button:nth-child(1)',
    'icons/light': '#icons button:nth-child(2)',
    slider: '#slider .value-slider',
    hue: '#hue .value-slider',
  };
</script>

<script lang="ts">
  import { Moon, Sun } from '@lucide/svelte';
  import SegmentedChoice from '$lib/components/SegmentedChoice.svelte';
  import ValueSlider from '$lib/components/ValueSlider.svelte';
  let checked = $state([true, false, true, false]);
  let width = $state('normal');
  let mode = $state('light');
  let contrast = $state(30);
  let hue = $state(210);
</script>

<label class="checkbox" style:left="24px" style:top="24px">
  <input type="checkbox" bind:checked={checked[0]} data-measure="on/box" />Keep running in the tray
</label>
<label class="checkbox" style:left="24px" style:top="56px">
  <input type="checkbox" bind:checked={checked[1]} data-measure="off/box" />Start with Windows
</label>
<label class="checkbox" style:left="24px" style:top="88px">
  <input type="checkbox" bind:checked={checked[2]} disabled data-measure="on-disabled/box" />Desktop
  alerts
</label>
<label class="checkbox" style:left="24px" style:top="120px">
  <input type="checkbox" bind:checked={checked[3]} disabled data-measure="off-disabled/box" />Chime
</label>

<div id="segmented" style:left="280px" style:top="24px">
  <SegmentedChoice
    label="Chat width"
    options={[
      { id: 'narrow', name: 'Narrow' },
      { id: 'normal', name: 'Normal' },
      { id: 'wide', name: 'Wide' },
    ]}
    value={width}
    onchange={(value) => (width = value)}
  />
</div>
<div id="icons" style:left="280px" style:top="76px">
  <SegmentedChoice
    label="Mode"
    options={[
      { id: 'dark', name: 'Dark', icon: Moon },
      { id: 'light', name: 'Light', icon: Sun },
    ]}
    value={mode}
    onchange={(value) => (mode = value)}
  />
</div>
<div id="slider" class="wide" style:left="280px" style:top="124px">
  <ValueSlider
    label="Contrast"
    value={contrast}
    least={-100}
    most={100}
    step={5}
    valueText="{contrast}%"
    onchange={(value) => (contrast = value)}
  />
</div>
<div
  id="hue"
  class="wide"
  style:left="280px"
  style:top="164px"
  style:--thumb-color="hsl({hue} 100% 50%)"
>
  <ValueSlider
    label="Hue"
    value={hue}
    least={0}
    most={360}
    step={1}
    valueText="{hue}°"
    hue
    onchange={(value) => (hue = value)}
  />
</div>

<style>
  .checkbox,
  div {
    position: absolute;
  }
  .wide {
    display: flex;
    width: 240px;
  }
</style>
