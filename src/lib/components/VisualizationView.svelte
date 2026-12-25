<script lang="ts">
  import { onMount } from 'svelte';
  import { Maximize2, PanelRightOpen, RotateCcw } from '@lucide/svelte';
  import { artifactPreviewUrl } from '$lib/transport';
  import type { Visualization } from '$lib/visualizations';
  import { visualizationPreview } from '$lib/visualization-preview';
  import { appearance } from '$lib/appearance.svelte';
  import { frameBox, frameKey, frameLook } from '$lib/frame-look';
  import type { Artifact } from '$lib/artifacts';
  let {
    visual,
    messageId,
    openArtifact,
  }: {
    visual: Visualization;
    messageId: string;
    openArtifact: (artifact: Artifact, mode?: 'modal' | 'panel') => void;
  } = $props();
  let url = $state('');
  let error = $state('');
  let restart = $state(0);
  let frame = $state<HTMLIFrameElement>();
  let height = $state(96);
  let sizeToken = '';
  const look = $derived(frameKey(appearance, 'visual', visual.source));
  const scale = $derived(appearance.chatScale);
  const artifact = $derived<Artifact>({
    id: `${messageId}:visual:${visual.id}`,
    title: visual.title,
    language: 'html',
    source: visual.source,
    visualization: true,
    revision: visual.revision,
  });
  onMount(() => {
    void artifactPreviewUrl()
      .then((value) => (url = value))
      .catch(() => (error = 'Preview unavailable. Open the source to view or download it.'));
    function resize(event: MessageEvent) {
      const data = event.data;
      // Untrusted presentation telemetry can only resize its own bounded frame.
      if (
        !frame ||
        event.source !== frame.contentWindow ||
        data?.type !== 'studio-visualization-size' ||
        data.token !== sizeToken ||
        typeof data.height !== 'number' ||
        !Number.isFinite(data.height) ||
        data.height < 0
      )
        return;
      height = Math.max(24, Math.ceil(data.height));
    }
    window.addEventListener('message', resize);
    return () => window.removeEventListener('message', resize);
  });
  async function initialize(event: Event) {
    const frame = event.currentTarget as HTMLIFrameElement;
    if (frame.dataset.initialized) return;
    frame.dataset.initialized = 'true';
    const token = (sizeToken = crypto.randomUUID());
    const look = await frameLook(appearance, 'visual', visual.source);
    frame.contentWindow?.postMessage(visualizationPreview(visual.source, look, token), '*');
  }
</script>

<section class="visualization" aria-label={visual.title}>
  {#if error}<p role="status">
      {error}
    </p>{:else if url}<div style:height={scale === 1 ? undefined : `${height * scale}px`}>
      {#key `${visual.revision}:${restart}:${look}`}<iframe
          bind:this={frame}
          title={`${visual.title} visualization`}
          src={url}
          style={frameBox(scale)}
          style:height={`${height}px`}
          sandbox="allow-scripts"
          referrerpolicy="no-referrer"
          allow="camera 'none'; microphone 'none'; geolocation 'none'; clipboard-read 'none'; clipboard-write 'none'"
          onload={initialize}
        ></iframe>{/key}
    </div>{:else}<p role="status">Loading visualization…</p>{/if}
  <div class="visualization-actions">
    <button
      class="icon-button"
      aria-label={`Restart ${visual.title}`}
      title="Restart"
      onclick={() => restart++}><RotateCcw size={15} /></button
    >
    <button
      class="icon-button"
      aria-label={`Open ${visual.title} in side panel`}
      title="Open in side panel"
      onclick={() => openArtifact(artifact, 'panel')}><PanelRightOpen size={15} /></button
    >
    <button
      class="icon-button"
      aria-label={`Expand ${visual.title}`}
      title="Expand and view source"
      onclick={() => openArtifact(artifact)}><Maximize2 size={15} /></button
    >
  </div>
</section>

<style>
  .visualization {
    min-width: 0;
    position: relative;
    margin: 0 0 12px;
    padding-bottom: calc(22px * var(--control-scale));
  }
  .visualization-actions {
    position: absolute;
    bottom: 0;
    right: 0;
    display: flex;
    gap: 2px;
    opacity: 0;
    transition: opacity var(--duration) ease;
  }
  .visualization:hover .visualization-actions,
  .visualization:focus-within .visualization-actions {
    opacity: 1;
  }
  .visualization-actions button {
    width: calc(26px * var(--control-scale));
    height: calc(22px * var(--control-scale));
    border-radius: var(--radius-sm);
    color: var(--text-muted);
  }
  @media (hover: none), (max-width: 700px) {
    .visualization-actions {
      opacity: 1;
    }
    .visualization {
      padding-bottom: calc(34px * var(--control-scale));
    }
    .visualization-actions button {
      width: calc(36px * var(--control-scale));
      height: calc(34px * var(--control-scale));
    }
  }
  iframe {
    display: block;
    border: 0;
    width: 100%;
    background: transparent;
  }
  p {
    font-size: var(--text-sm);
  }
</style>
