<script lang="ts">
  import { Check, Play } from '@lucide/svelte';
  import { appearance } from '$lib/appearance.svelte';
  import { minutes } from '$lib/clock';
  import { agoText, rowMarked, standText, type RowStand } from '$lib/row-stand';
  import RowMark from './RowMark.svelte';
  // What the end of a chat's row tells of how it ended, that it asks or that it was read: a tag
  // with its time, a mark, or since when it is so (src/lib/row-ways.ts). The row's description reads
  // the same through `id`, also where nothing of it shows, and its text stays its title: the words
  // are drawn by the styles. One that works or waits tells of that itself.
  let { id, stand, since }: { id: string; stand: RowStand; since?: number } = $props();
  const ways = $derived(appearance.settings.rows);
  const ago = $derived(since === undefined ? undefined : agoText(minutes.now - since));
  const marked = $derived(rowMarked(stand, since, ways));
  const onPrint = $derived(ways.mark.includes('badge'));
  const tag = $derived(marked && ways.mark.includes('tag'));
  // Where nobody noted since when, its mark stands in the tag in the place of that.
  const glyph = $derived(!onPrint || !ago);
  const mark = $derived(!tag && marked && !onPrint);
  const read = $derived(stand === 'read' && !!ago);
  const time = $derived(!tag && read && ways.read.includes('time'));
  const check = $derived(read && !marked && ways.read.includes('check'));
</script>

{#if stand !== 'works' && stand !== 'waits'}<i
    class="row-end"
    class:nothing={!tag && !mark && !time && !check}
    class:conversation-finished={stand === 'done' || stand === 'bad'}
    class:conversation-waiting={stand === 'asks'}
    class:conversation-cut={stand === 'cut'}
    {id}
    role="img"
    aria-label={standText(stand, ago)}
    aria-hidden="true"
    >{#if tag}<span class="row-tag" data-says={ago}
        >{#if glyph}{#if stand === 'asks'}<b class="row-asks" data-says="?"
            ></b>{:else if stand === 'bad'}<b data-says="!"></b>{:else if stand === 'cut'}<Play
              size={9}
              fill="currentColor"
            />{:else}<Check
              size={10}
              strokeWidth={3.6}
            />{/if}{/if}</span
      >{/if}{#if mark}<RowMark {stand} />{/if}{#if time}<span class="row-since" data-says={ago}
      ></span>{/if}{#if check}<RowMark {stand} />{/if}</i
  >{/if}

<style>
  .row-end {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
    font-style: normal;
  }
  .nothing {
    display: none;
  }
  .row-tag {
    display: flex;
    align-items: center;
    gap: 4px;
    height: calc(20px * var(--control-scale));
    margin-right: -3px;
    padding: 0 7px;
    border-radius: var(--radius-full);
    background: var(--is);
    color: var(--bg-sidebar);
    font-size: calc(11.5px * var(--text-scale));
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    line-height: 1;
    white-space: nowrap;
  }
  :is(.row-tag, .row-since)::after,
  .row-tag b::before {
    content: attr(data-says);
  }
  .row-tag:not([data-says])::after {
    content: none;
  }
  .row-tag > :global(svg) {
    margin-left: -1px;
  }
  .row-tag b {
    font-size: calc(12px * var(--text-scale));
    font-weight: 700;
  }
  /* On the row's own ground, whatever is lit there. */
  :global(.is-dim) .row-tag {
    background: var(--under);
    color: var(--is);
    font-weight: 500;
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--is) 48%, transparent);
  }
  .row-since {
    color: var(--row-dim);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
</style>
