<script lang="ts">
  import { X } from '@lucide/svelte';
  import { tick } from 'svelte';
  import { closeOnBackdrop } from '$lib/dialog-backdrop';
  import { imageUrl, isInline, type ChatImage, type DraftImage } from '$lib/images';
  import { attachedImage, chatImageUrl, readChatImage, watchRelayConnection } from '$lib/transport';
  type Shown = ChatImage | DraftImage;
  let { images, remove }: { images: Shown[]; remove?: (id: string) => void } = $props();
  let preview = $state<Shown>();
  let dialog = $state<HTMLDialogElement>();
  function close() {
    dialog?.close();
    preview = undefined;
  }
  /**
   * Shows an image wherever its bytes are: a draft's in this window's memory, or where its draft
   * came from, this device or another (`attachedImage`), a stored one through the desktop's image
   * protocol or the relay's image store, and one saved inline before the image store in the message
   * itself. An object URL this makes is released with the image.
   */
  function source(img: HTMLImageElement, image: Shown) {
    let current = image;
    let missing = false;
    let url: string | undefined;
    const release = () => {
      if (url) URL.revokeObjectURL(url);
      url = undefined;
    };
    const unavailable = () => {
      missing = true;
      img.removeAttribute('src');
      img.alt = `${current.name} is not available on this device`;
      img.title = img.alt;
    };
    async function show(image: Shown) {
      missing = false;
      img.alt = image.name;
      img.removeAttribute('title');
      if ('blob' in image && image.blob) {
        url = URL.createObjectURL(image.blob);
        img.src = url;
        return;
      }
      if (isInline(image)) {
        img.src = imageUrl(image);
        return;
      }
      const direct = chatImageUrl(image.hash);
      if (direct) {
        img.src = direct;
        return;
      }
      try {
        // Those the composer shows, which can be removed, may be on this device alone.
        const blob = await (remove ? attachedImage(image) : readChatImage(image.hash));
        if (current.id !== image.id) return;
        url = URL.createObjectURL(blob);
        img.src = url;
      } catch {
        if (current.id === image.id) unavailable();
      }
    }
    img.addEventListener('error', unavailable);
    void show(image);
    // The relay may have one this device lacks, once it is reached: the app starts before that.
    const stopWatching = watchRelayConnection((ready) => {
      if (ready && missing) void show(current);
    });
    return {
      update(next: Shown) {
        // A draft another device writes on comes again with the images it had, which go on showing;
        // one that could not be read is tried again.
        if (next === current) return;
        const shown = next.id === current.id && !missing;
        current = next;
        if (shown) return;
        release();
        void show(next);
      },
      destroy() {
        stopWatching();
        img.removeEventListener('error', unavailable);
        release();
      },
    };
  }
</script>

<div class="image-attachments" aria-label={remove ? 'Attached images' : 'Message images'}>
  {#each images as image (image.id)}
    <div class="image-attachment">
      <button
        type="button"
        class="image-thumbnail"
        title={image.name}
        aria-label={`Preview ${image.name}`}
        onclick={async () => {
          preview = image;
          await tick();
          dialog?.showModal();
        }}
      >
        <img use:source={image} alt={image.name} />
      </button>
      {#if remove}<button
          type="button"
          class="image-remove"
          aria-label={`Remove ${image.name}`}
          onclick={() => remove?.(image.id)}><X size={12} /></button
        >{/if}
    </div>
  {/each}
</div>
<dialog
  bind:this={dialog}
  class="image-preview"
  aria-label="Image preview"
  onclose={() => {
    // The event arrives after the dialog closed, so a preview opened meanwhile keeps its image.
    if (!dialog?.open) preview = undefined;
  }}
  {@attach closeOnBackdrop}
>
  {#if preview}
    <div class="image-preview-heading">
      <span>{preview.name}</span><button
        type="button"
        class="icon-button"
        aria-label="Close image preview"
        onclick={close}><X size={18} /></button
      >
    </div>
    <img use:source={preview} alt={preview.name} />
  {/if}
</dialog>
