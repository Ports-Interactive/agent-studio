<script module lang="ts">
  import { modelMark } from '$lib/model-marks';
  import type { RowStand } from '$lib/row-stand';

  type Chat = { title: string; stand: RowStand; ago?: number; plan?: number } & {
    model: string;
    account: string;
  };
  const MINUTE = 60_000;
  // Chats nobody has, one for each way a row can stand.
  const chats: Chat[] = [
    { title: 'Larger hours on a phone', stand: 'works', plan: 60, model: 'Sonnet 5.6', account: 'green' },
    { title: 'Which map should the harbours use', stand: 'asks', ago: 2 * MINUTE, model: 'Fable 5.2', account: 'orange' },
    { title: 'Read the forecast twice a day', stand: 'done', ago: 14 * MINUTE, model: 'Sonnet 5.6', account: 'orange' },
    { title: 'Keep the last station on the phone', stand: 'waits', model: 'Fable 5.2', account: 'violet' },
    { title: 'Names of the islands in both languages', stand: 'read', ago: 70 * MINUTE, model: 'Haiku 5.5', account: 'red' },
    { title: 'Move the site to the new server', stand: 'bad', ago: 6 * MINUTE, model: 'Opus 5.6', account: 'brown' },
  ];
</script>

<script lang="ts">
  import { appearance } from '$lib/appearance.svelte';
  import { minutes } from '$lib/clock';
  import { rowClass, rowMarked } from '$lib/row-stand';
  import { Moon } from '@lucide/svelte';
  import ChatUses from './ChatUses.svelte';
  import RowEnd from './RowEnd.svelte';
  import RowLights from './RowLights.svelte';
  import RowMark from './RowMark.svelte';
  import RowTitle from './RowTitle.svelte';
  // The sidebar's rows as chosen beside it: the sidebar itself is out of sight on a phone.
  const id = $props.id();
  const ways = $derived(appearance.settings.rows);
</script>

<div class="conversation-list sample" aria-hidden="true" inert>
  {#each chats as chat, at (chat.title)}
    {@const since = chat.ago === undefined ? undefined : minutes.now - chat.ago}
    {@const marked = rowMarked(chat.stand, since, ways)}
    <div
      class={['conversation-row', rowClass(chat.stand, marked), chat.plan && 'planned']}
      style:--at={chat.plan ? `${chat.plan}%` : undefined}
    >
      {#if marked}<RowLights />{/if}
      <div class="conversation-item">
        <ChatUses
          id={`${id}-${at}`}
          mark={modelMark('claude', chat.model)}
          color={`var(--account-${chat.account})`}
          label=""
        />{#if marked && ways.mark.includes('badge')}<RowMark stand={chat.stand} on />{/if}<RowTitle
          title={chat.title}
          stand={chat.stand}
          {marked}
        />{#if chat.stand === 'works'}<span class="conversation-running">23m 28s</span
          >{:else if chat.stand === 'waits'}<Moon size={14} class="conversation-resting" />{/if}<RowEnd id={`${id}-${at}-stands`} stand={chat.stand} {since} />
      </div>
    </div>
  {/each}
</div>

<style>
  .sample {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 1px;
    margin: 0;
    padding-block: 8px;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-sidebar);
  }
  .sample .conversation-item {
    box-sizing: border-box;
    display: flex;
    align-items: center;
  }
</style>
