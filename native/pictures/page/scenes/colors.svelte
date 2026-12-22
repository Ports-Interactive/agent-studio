<script module lang="ts">
  export const measures = {
    accent: '#accent .well',
    'accent/popover': '#accent .picker',
    'accent/area': '#accent .area',
    'accent/hue': '#accent .value-slider',
    'accent/text': '#accent .entry input',
    compact: '#compact .well',
  };
</script>

<script lang="ts">
  import ColorPicker from '$lib/components/ColorPicker.svelte';
  // The desktop's picker has none of the browser's own (ColorPicker.svelte).
  delete (globalThis as { EyeDropper?: unknown }).EyeDropper;
  let accent = $state('#c4e88c');
  let text = $state('#e8a33d');
  const suggestions = ['#c4e88c', '#8ab4f8', '#f28b82', '#fdd663', '#c58af9'].map((color, at) => ({
    name: `Suggestion ${at + 1}`,
    color,
  }));
</script>

<div id="accent" style:left="24px">
  <ColorPicker
    label="Accent"
    value={accent}
    {suggestions}
    onchange={(color) => (accent = color)}
    onreset={() => {}}
  />
</div>
<div id="compact" style:left="300px">
  <ColorPicker compact label="Warning" value={text} onchange={(color) => (text = color)} />
</div>

<style>
  div {
    position: absolute;
    top: 24px;
    width: 200px;
  }
</style>
