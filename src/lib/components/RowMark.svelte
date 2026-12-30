<script lang="ts">
  import { Check, Play } from '@lucide/svelte';
  import type { RowStand } from '$lib/row-stand';
  // How a chat ended, or that it asks, as a small disc: on the mark of what the chat uses, or at the
  // end of its row (src/lib/row-ways.ts).
  let { stand, on = false }: { stand: RowStand; on?: boolean } = $props();
</script>

<i class="row-mark" class:hollow={stand === 'read'} class:on aria-hidden="true"
  >{#if stand === 'asks'}<b class="row-asks" data-says="?"></b>{:else if stand === 'bad'}<b
      data-says="!"
    ></b>{:else if stand === 'cut'}<Play size={on ? 7 : 8} fill="currentColor" />{:else}<Check
      size={on ? 8 : 9}
      strokeWidth={3.8}
      absoluteStrokeWidth={false}
    />{/if}</i
>

<style>
  .row-mark {
    display: grid;
    flex: none;
    place-items: center;
    width: calc(14px * var(--control-scale));
    height: calc(14px * var(--control-scale));
    border-radius: 50%;
    background: var(--is);
    color: var(--bg-sidebar);
    font: 700 calc(10px * var(--control-scale)) / 1 var(--font-sans);
  }
  /* It adds no text to the row, whose text stays its title. */
  b::before {
    content: attr(data-says);
  }
  /* Its middle is a little left of where it looks to be. */
  .row-mark > :global(.lucide-play) {
    margin-left: 1px;
  }
  .hollow {
    background: transparent;
    color: var(--is);
    box-shadow: inset 0 0 0 1.4px color-mix(in srgb, var(--is) 65%, transparent);
  }
  /* At the lower corner of the print, on a rim of the row's own ground that ends before the name begins, whose first
     letter it would cut into: a j reaches further to the left than where that is. */
  .on {
    position: absolute;
    z-index: 1;
    top: 50%;
    left: calc(var(--name-in) - 2.5px - 12px * var(--control-scale));
    width: calc(12px * var(--control-scale));
    height: calc(12px * var(--control-scale));
    margin-top: 1.5px;
    box-shadow: 0 0 0 2px var(--under);
    font-size: calc(9px * var(--control-scale));
  }
  .on.hollow {
    background: var(--under);
    box-shadow:
      0 0 0 2px var(--under),
      inset 0 0 0 1.4px color-mix(in srgb, var(--is) 65%, transparent);
  }
</style>
