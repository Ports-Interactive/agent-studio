<script module lang="ts">
  const thumbnail = (at: number) => `.image-attachment:nth-child(${at}) .image-thumbnail`;
  export const measures = {
    'attached-0/open': thumbnail(1),
    'attached-1/open': thumbnail(2),
    'attached-2/open': thumbnail(3),
  };
  export const ready = () => new Promise<void>((next) => setTimeout(next, 200));
</script>

<script lang="ts">
  import ImageAttachments from '$lib/components/ImageAttachments.svelte';

  const images = ['pair-0', 'gallery-1', 'icon-0', 'missing'].map((name) => ({
    id: name,
    name: `${name}.png`,
    mediaType: 'image/png' as const,
    hash: name,
    bytes: 1000,
  }));
</script>

<div class="message user"><ImageAttachments {images} /></div>

<style>
  .message {
    position: absolute;
    left: 24px;
    top: 24px;
    width: 560px;
    margin: 0;
    padding: 0;
  }
</style>
