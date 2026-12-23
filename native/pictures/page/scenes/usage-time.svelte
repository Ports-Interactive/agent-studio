<script module lang="ts">
  /** The report's head and its first parts, and what a step presses or points at. */
  export const measures = {
    'time-report': '.time-dialog',
    copy: '.time-dialog .quiet-button',
    scopes: '.scope > .tabs',
    'time-scope/reply': '.scope > .tabs button:last-child',
    earlier: '.stepper .icon-button:first-child',
    later: '.stepper .icon-button:last-child',
    total: '.hero > .total',
    families: '.hero > .families',
    ribbon: '.ribbon',
    'part/timeline': '.card:has(#time-timeline)',
    'part/replies': '.card:has(#time-replies)',
    'part/steps': '.card:has(#time-steps)',
    'steps by': '.card-heading > .tabs',
    'steps-by/notes': '.card-heading > .tabs button:last-child',
    'part/agents': '.card:has(#time-agents)',
  };
  /** Nothing is written before the report opens, whose letters would be another font's until then. */
  export const ready = async () => {
    const fonts = ['Geist Variable', 'Geist Mono Variable'];
    await Promise.all(fonts.map((font) => document.fonts.load(`12px "${font}"`)));
  };
</script>

<script lang="ts">
  import TimeReportDialog from '$lib/components/TimeReportDialog.svelte';
  import type { Conversation } from '$lib/domain';
  import saved from '../../workspaces/time.json';

  const chats = saved.conversations as unknown as Conversation[];
  const replies = chats[0].messages.filter(({ role }) => role === 'assistant');
  const opens: { name: string; chat: Conversation; reply?: string }[] = [
    { name: 'chat', chat: chats[0] },
    { name: 'long', chat: chats[0], reply: replies[0].id },
    { name: 'plain', chat: chats[0], reply: replies[2].id },
    { name: 'none', chat: chats[1] },
    { name: 'many', chat: chats[2] },
  ];
  let open = $state<(typeof opens)[number]>();
</script>

{#each opens as item, n (item.name)}
  <button
    type="button"
    aria-label={item.name}
    data-measure={`open/${item.name}`}
    style:left={`${20 + n * 20}px`}
    onclick={() => (open = item)}
  ></button>
{/each}
{#if open}
  <TimeReportDialog
    messages={open.chat.messages}
    title={open.chat.title}
    folder={open.chat.location?.path}
    initial={open.reply}
    close={() => (open = undefined)}
  />
{/if}

<style>
  /* It means to hide what holds no calls, though Svelte leaves white space in it. */
  :global(.time-dialog .pair:not(:has(*))) {
    display: none;
  }
  button {
    position: absolute;
    top: 20px;
    width: 14px;
    height: 14px;
    border-radius: 0;
    background: var(--border);
  }
</style>
