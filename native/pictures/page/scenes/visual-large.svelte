<script module lang="ts">
  export const measures = {
    'artifact-viewer': '#artifact-viewer',
    'artifact-viewer/content': '#artifact-viewer .artifact-content',
  };

  /** The frame of a page says nothing of what it has drawn. */
  export const ready = () => new Promise<void>((next) => setTimeout(next, 800));
</script>

<script lang="ts">
  import ArtifactViewer from '$lib/components/ArtifactViewer.svelte';
  import source from '../../samples/visual.html?raw';
</script>

<div class="chat-workspace card-layout">
  <section class="chat-layout"></section>
  <ArtifactViewer
    artifact={{ id: 'visual', title: 'Replies', language: 'html', source, visualization: true }}
    mode="modal"
    changeMode={() => {}}
    close={() => {}}
  />
</div>

<style>
  .chat-workspace {
    position: absolute;
    inset: 0;
  }
</style>
