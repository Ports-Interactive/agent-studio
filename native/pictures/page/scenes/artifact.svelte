<script module lang="ts">
  const of = (part: string) => `#artifact-viewer ${part}`;
  export const measures = {
    chat: '.chat-layout',
    'artifact-viewer': '#artifact-viewer',
    'artifact-viewer/turn': of('[aria-label^="Open in"]'),
    'artifact-viewer/close': of('[aria-label="Close artifact"]'),
    'artifact-viewer/view/preview': of('[role="tab"]:nth-child(1)'),
    'artifact-viewer/view/source': of('[role="tab"]:nth-child(2)'),
    'artifact-viewer/restart': of('[aria-label="Restart preview"]'),
    'artifact-viewer/download': of('[aria-label="Download"]'),
    'artifact-viewer/content': of('.artifact-content'),
  };

  /** The frame of a page says nothing of what it has drawn. */
  export const ready = () => new Promise<void>((next) => setTimeout(next, 800));
</script>

<script lang="ts">
  import ArtifactViewer from '$lib/components/ArtifactViewer.svelte';
  import source from '../../samples/artifact.html?raw';

  let mode = $state<'modal' | 'panel'>('panel');
</script>

<div class="chat-workspace card-layout">
  <section class="chat-layout"></section>
  <ArtifactViewer
    artifact={{ id: 'notes', title: 'Release notes', language: 'html', source }}
    {mode}
    takeFocus={false}
    changeMode={(next) => (mode = next)}
    close={() => {}}
  />
</div>

<style>
  .chat-workspace {
    position: absolute;
    inset: 0;
  }
  /* 1.x's scrollbars stand on the page's own white beside the source, where nobody sees them. */
  .chat-workspace :global(.artifact-content:has(pre)) {
    background: var(--code-bg);
  }
</style>
