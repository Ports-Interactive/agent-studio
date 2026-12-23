<!-- A text as 1.x renders it, at a place of the window. -->
<script lang="ts">
  import { renderMarkdown } from '$lib/markdown';
  type Props = {
    id: string;
    text: string;
    left?: number;
    top?: number;
    /** As narrow as a side panel has it. */
    narrow?: boolean;
    width?: number;
    tone?: string;
  };
  let {
    id,
    text,
    left = 24,
    top = 24,
    narrow = false,
    width = narrow ? 330 : 720,
    tone = '',
  }: Props = $props();
  // Named as the native side names them: a block, and a link or a control by the item it is in.
  const blocks = (element: HTMLElement) =>
    [...element.children].forEach((child, at) => {
      child.setAttribute('data-measure', `${id}/${at}`);
      const name = (kind: string) => `${kind}-${at * 2 ** 32}`;
      // One in several lines has no place of its own, as that of the longest text's second block.
      if (!narrow && child instanceof HTMLParagraphElement && at !== 1)
        child
          .querySelectorAll('a')
          .forEach((link, number) =>
            link.setAttribute('data-measure', `${name('text')}/link ${number}`),
          );
      if (child.matches('.code-block'))
        child.querySelector('.code-copy')?.setAttribute('data-measure', `${name('code')}/copy`);
      // A browser draws gray letters all over a page that shows a table to scroll, and native none:
      // here it is cut where it stands, with the room of its scrollbar beneath it, which only the
      // native side shows then.
      if (narrow && child instanceof HTMLTableElement && child.scrollWidth > child.clientWidth) {
        child.style.overflow = 'hidden';
        child.style.paddingBottom = '10px';
      }
    });
</script>

<div class="place" style:left="{left}px" style:top="{top}px" style:width="{width}px">
  <!-- eslint-disable-next-line svelte/no-at-html-tags -->
  <div class="prose {tone}" {@attach blocks}>{@html renderMarkdown(text)}</div>
</div>

<style>
  .place {
    position: absolute;
    display: flow-root;
  }
  /* ToolActivity.svelte's. */
  .progress-message {
    color: var(--text-secondary);
  }
  .reasoning-text {
    font-size: calc(13px * var(--chat-scale));
    color: var(--text-muted);
  }
</style>
