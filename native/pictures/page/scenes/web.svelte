<script module lang="ts">
  const frames = {
    visual: '.visual iframe',
    artifact: '.artifact iframe',
    large: '.large .artifact-content',
    screen: '.screen .screen-frame',
    model: '.model .model-stage',
    video: 'video',
  };
  export const measures = { ...frames, dialog: 'dialog:modal' };

  /** Waits until every page has drawn what it shows. */
  export async function ready() {
    const drawn = () =>
      Object.values(frames).every((selector) => document.querySelector(selector)) &&
      !!document.querySelector('.model-canvas') &&
      !document.querySelector('.model-note') &&
      document.querySelector('video')!.readyState >= 2 &&
      document.querySelector('.visual iframe')!.getBoundingClientRect().height !== 96;
    while (!drawn()) await new Promise((next) => setTimeout(next, 50));
    // Frames of other origins say nothing of what they have drawn.
    await new Promise((next) => setTimeout(next, 800));
  }
</script>

<script lang="ts">
  import ArtifactViewer from '$lib/components/ArtifactViewer.svelte';
  import ConnectionDialog from '$lib/components/ConnectionDialog.svelte';
  import ModelStage from '$lib/components/ModelStage.svelte';
  import ScreenView from '$lib/components/ScreenView.svelte';
  import VisualizationView from '$lib/components/VisualizationView.svelte';
  import { ModelPane } from '$lib/model-pane.svelte';
  import { sample } from '../transport';

  let open = $state(false);
  const file = { index: 0, name: 'figure.glb', mediaType: 'model/gltf-binary', bytes: 1000 };
  const pane = new ModelPane(() => ({ runId: 'run', toolId: 'tool', file: file as never }));
  const nothing = () => {};
</script>

<button class="secondary" data-measure="open" onclick={() => (open = true)}>Over it</button>
{#await sample('visual.html') then source}
  <div class="visual">
    <VisualizationView
      visual={{ id: 'visual', title: 'Replies', source, revision: 1 }}
      messageId="message"
      openArtifact={nothing}
    />
  </div>
  <div class="viewer large">
    <ArtifactViewer
      artifact={{ id: 'large', title: 'Replies', language: 'html', source, visualization: true }}
      mode="panel"
      takeFocus={false}
      changeMode={nothing}
      close={nothing}
    />
  </div>
{/await}
{#await sample('artifact.html') then source}
  <div class="viewer artifact">
    <ArtifactViewer
      artifact={{ id: 'artifact', title: 'Release notes', language: 'html', source }}
      mode="panel"
      takeFocus={false}
      changeMode={nothing}
      close={nothing}
    />
  </div>
{/await}
<div class="screen">
  <ScreenView
    environmentId="environment"
    id="screen"
    computerName="This computer"
    online
    chat={nothing}
    deleted={nothing}
  />
</div>
<div class="model"><ModelStage {pane} place="inline" /></div>
<!-- svelte-ignore a11y_media_has_caption -->
<video src="/samples/clip.webm" controls playsinline preload="metadata"></video>
{#if open}<ConnectionDialog title="Over it" close={() => (open = false)}>
    <p>Pages under a dialog are blurred like the rest.</p>
  </ConnectionDialog>{/if}

<style>
  button {
    position: absolute;
    left: 24px;
    top: 672px;
  }
  .visual,
  .screen,
  .model,
  video {
    position: absolute;
  }
  .visual {
    left: 24px;
    top: 24px;
    width: 360px;
  }
  /* The viewers' own room, without the header and the bar that part 2 brings. */
  .viewer {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }
  .viewer :global(#artifact-viewer) {
    position: absolute;
    left: 408px;
    top: 24px;
    width: 372px;
    height: 300px;
    min-width: 0;
    border: 0;
    animation: none;
  }
  .large :global(#artifact-viewer) {
    left: 804px;
    top: 348px;
  }
  .viewer :global(#artifact-viewer > header),
  .viewer :global(#artifact-viewer > .artifact-toolbar),
  .viewer :global(#artifact-viewer > footer),
  .screen :global(.screen-toolbar) {
    display: none;
  }
  .screen {
    left: 804px;
    top: 24px;
    width: 372px;
    height: 300px;
    display: flex;
  }
  .screen :global(.screen-page) {
    padding: 0;
  }
  .model {
    left: 24px;
    top: 420px;
    width: 360px;
  }
  video {
    left: 408px;
    top: 420px;
    width: 372px;
    height: 210px;
    background: var(--viewer-scrim);
    object-fit: contain;
  }
</style>
