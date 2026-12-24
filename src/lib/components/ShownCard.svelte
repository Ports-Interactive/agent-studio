<script lang="ts">
  import type { Artifact } from '$lib/artifacts';
  import type { PlacedPart } from '$lib/markdown';
  import SentFilesView from './SentFilesView.svelte';
  import VisualizationView from './VisualizationView.svelte';

  /** A visual or files a reply shows, at whichever of its places (src/lib/shown-places.ts). */
  let {
    part,
    messageId,
    connectionId,
    openArtifact,
  }: {
    part: PlacedPart;
    messageId: string;
    connectionId?: string;
    openArtifact: (artifact: Artifact, mode?: 'modal' | 'panel') => void;
  } = $props();
</script>

{#if part.type === 'visual'}
  <VisualizationView visual={part.visual} {messageId} {openArtifact} />
{:else}
  <SentFilesView groups={part.groups} {connectionId} />
{/if}
