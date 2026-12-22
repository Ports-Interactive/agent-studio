<script module lang="ts">
  export const measures = {
    model: '#model .picker-trigger',
    'model/popover': '#model .picker-popover',
    'model/options/opus': '#model .picker-option:nth-child(2)',
    theme: '#theme .picker-trigger',
    'theme/popover': '#theme .picker-popover',
    accent: '#accent .picker-trigger',
    icon: '#icon .picker-trigger',
    off: '#off .picker-trigger',
    font: '#font .picker-trigger',
    'font/popover': '#font .picker-popover',
    reasoning: '#reasoning .picker-trigger',
    'reasoning/popover': '#reasoning .picker-popover',
    'reasoning/options/slider/track': '#reasoning .slider-track',
  };
</script>

<script lang="ts">
  import { Gauge, Layers, Palette } from '@lucide/svelte';
  import ChoicePicker from '$lib/components/ChoicePicker.svelte';
  let model = $state('opus');
  let theme = $state('graphite');
  let font = $state('geist');
  let level = $state('high');
  const models = [
    { id: 'fable', name: 'Fable 5.2', detail: 'Most capable', mark: 'A', color: '#d97757' },
    { id: 'opus', name: 'Opus 5.6', detail: 'For complex work', mark: 'A', color: '#d97757' },
    { id: 'sonnet', name: 'Sonnet 5.6', mark: 'A', color: '#d97757' },
    {
      id: 'gpt',
      name: 'Astra 6.3',
      detail: 'Sign in again',
      attention: true,
      mark: 'C',
      color: '#8ab4f8',
    },
  ];
  const themes = [
    { id: 'graphite', name: 'Graphite' },
    { id: 'midnight', name: 'Midnight' },
    { id: 'forest', name: 'Forest' },
  ];
  const fonts = ['Geist', 'Inter', 'Fira Code', 'JetBrains Mono', 'Source Serif'].map((name) => ({
    id: name.toLowerCase().replace(' ', '-'),
    name,
  }));
  const levels = ['Low', 'Medium', 'High', 'Extra high', 'Max'].map((name) => ({
    id: name.toLowerCase().replace(' ', '-'),
    name,
  }));
</script>

<div id="model" style:left="24px" style:top="24px">
  <ChoicePicker options={models} value={model} label="Model" onchange={(id) => (model = id)} />
</div>
<div id="theme" class="wide" style:left="360px" style:top="24px">
  <ChoicePicker field options={themes} value={theme} label="Theme" onchange={(id) => (theme = id)}>
    {#snippet icon()}<Palette size={15} />{/snippet}
  </ChoicePicker>
</div>
<div id="accent" style:left="160px" style:top="24px">
  <ChoicePicker accent options={themes} value="forest" label="Mode" onchange={() => {}}>
    {#snippet icon()}<Layers size={15} />{/snippet}
  </ChoicePicker>
</div>
<div id="icon" style:left="300px" style:top="24px">
  <ChoicePicker
    iconOnly
    options={themes}
    value={theme}
    label="Theme"
    onchange={(id) => (theme = id)}
  >
    {#snippet icon()}<Palette size={16} />{/snippet}
  </ChoicePicker>
</div>
<div id="off" style:left="24px" style:top="76px">
  <ChoicePicker disabled options={themes} value={theme} label="Theme" onchange={() => {}} />
</div>
<div id="font" class="wide" style:left="360px" style:top="76px">
  <ChoicePicker
    field
    searchable
    options={fonts}
    value={font}
    label="Font"
    onchange={(id) => (font = id)}
  />
</div>
<div id="reasoning" style:left="160px" style:top="76px">
  <ChoicePicker
    slider
    options={levels}
    value={level}
    label="Reasoning"
    onchange={(id) => (level = id)}
  >
    {#snippet icon()}<Gauge size={15} />{/snippet}
  </ChoicePicker>
</div>

<style>
  div {
    position: absolute;
  }
  .wide {
    width: 260px;
  }
</style>
