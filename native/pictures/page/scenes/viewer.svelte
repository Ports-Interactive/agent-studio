<script module lang="ts">
  export { shows as ready } from '../Shown.svelte';
  const bar = (name: string) => `.zoom-bar [aria-label="${name}"]`;
  export const measures = {
    // What the viewer lies over is out of sight.
    'reply/run/lone/0/0/open':
      'body:not(:has(dialog[open])) .sent-files:nth-child(1) .result-image button',
    close: '.file-viewer-close',
    next: '.file-viewer-step.next',
    previous: '.file-viewer-step.previous',
    'viewer/heading': '.file-viewer-heading',
    'zoom-bar/Zoom out': bar('Zoom out'),
    'zoom-bar/Zoom in': bar('Zoom in'),
    'zoom-bar/Fit to window': bar('Fit to window'),
    'zoom-bar/Actual size': bar('Actual size'),
    'table-page/run/table/2/0/sheets/sheet 1': '.sheet-tab:nth-child(2)',
  };
</script>

<script lang="ts">
  import Shown from '../Shown.svelte';
</script>

<Shown sets={[['lone'], ['table'], ['document'], ['pair']]} />
