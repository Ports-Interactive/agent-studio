<script module lang="ts">
  export const measures = {
    'reply/visual/visual/restart': '.visualization-actions button:nth-child(1)',
    'reply/visual/visual/beside': '.visualization-actions button:nth-child(2)',
    'reply/visual/visual/expand': '.visualization-actions button:nth-child(3)',
  };

  /** Waits until its page told how high it is, and has drawn. */
  export async function ready() {
    const high = () => document.querySelector('iframe')?.getBoundingClientRect().height ?? 96;
    while (high() === 96) await new Promise((next) => setTimeout(next, 50));
    await new Promise((next) => setTimeout(next, 600));
  }
</script>

<script lang="ts">
  import VisualizationView from '$lib/components/VisualizationView.svelte';
  import { sample } from '../transport';
</script>

{#await sample('visual.html') then source}
  <div class="visual" data-measure="visual">
    <VisualizationView
      visual={{ id: 'visual', title: 'Replies', source, revision: 1 }}
      messageId="message"
      openArtifact={() => {}}
    />
  </div>
{/await}

<style>
  .visual {
    position: absolute;
    left: 24px;
    top: 24px;
    width: 360px;
    display: flow-root;
  }
</style>
