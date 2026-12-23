<script module lang="ts">
  const loaded = () =>
    [...document.querySelectorAll('img')].every((image) => image.complete) &&
    ![...document.querySelectorAll('[role="status"]')].some((note) =>
      note.textContent?.includes('Loading'),
    );
  /** Waits until every file shows. */
  export async function shows() {
    const next = () => new Promise((next) => setTimeout(next, 50));
    await next();
    while (!loaded()) await next();
    await next();
  }
</script>

<script lang="ts">
  // The files of a reply as its chat shows them, in the chat's width, with the viewer they open in.
  import FileViewer from '$lib/components/FileViewer.svelte';
  import SentFilesView from '$lib/components/SentFilesView.svelte';
  import { provideFileViewer } from '$lib/file-viewer.svelte';
  import type { SentFiles } from '$lib/sent-files';
  import files from '../workspaces/files.json';

  let {
    sets,
    width = 672,
    connectionId,
  }: { sets: (keyof typeof files)[][]; width?: number; connectionId?: string } = $props();
  const viewer = provideFileViewer();
</script>

<div class="shown" style:width={`${width}px`}>
  {#each sets as set (set[0])}
    <SentFilesView groups={set.map((name) => files[name] as SentFiles)} {connectionId} />
  {/each}
</div>
<FileViewer {viewer} chat="chat" />

<style>
  .shown {
    position: absolute;
    left: 24px;
    top: 24px;
  }
</style>
