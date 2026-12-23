<script module lang="ts">
  import { shows } from '../Shown.svelte';

  export async function ready() {
    await shows();
    const drawn = () =>
      !!document.querySelector('.model-canvas') &&
      !document.querySelector('.model-note') &&
      document.querySelector('video')!.readyState >= 2;
    while (!drawn()) await new Promise((next) => setTimeout(next, 50));
    await new Promise((next) => setTimeout(next, 600));
  }
  const file = '00000000-0000-4000-8000-00000000feed/samples';
  // What the viewer lies over is out of sight.
  const bare = 'body:not(:has(dialog[open]))';
  export const measures = {
    [`model-bar/${file}/1/0/in`]: `${bare} .model-view [aria-label="Zoom in"]`,
    [`model-bar/${file}/1/0/lighting`]: `${bare} .model-view .picker-trigger`,
    [`model-bar/${file}/1/0/expand`]: `${bare} .model-view [aria-label^="Expand"]`,
    [`video/${file}/2/0/expand`]: `${bare} [aria-label="Expand clip.webm"]`,
    [`sound/${file}/2/1/play`]: `${bare} .audio-play`,
    [`sound/${file}/2/1/mute`]: `${bare} .audio-mute`,
    [`sound-card/${file}/2/1/expand`]: `${bare} [aria-label="Expand tone.wav"]`,
    [`model-bar-large/${file}/1/0/in`]: '.model-expanded [aria-label="Zoom in"]',
    [`model-bar-large/${file}/1/0/lighting`]: '.model-expanded .picker-trigger',
    close: '.file-viewer-close',
    [`sound-large/${file}/2/1/play`]: '.audio-player.large .audio-play',
  };
</script>

<script lang="ts">
  import { pretendDesktop } from '../transport';
  import Shown from '../Shown.svelte';

  pretendDesktop();
</script>

<Shown sets={[['media']]} width={480} />
