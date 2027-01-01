<script lang="ts">
  // A /compact reply, the user's or Agent Studio's own while the chat was idle, as one quiet row
  // where it came instead of a reply of its own, with no heading, answer or footer (requested
  // 2026-12-20: "the auto compact looks weird and off from the rest (too much information and a
  // complete separated area)"). It says how the compaction went and the context it compacted with
  // what that left, as the context meter counts it, and a hairline runs on to the conversation's
  // edge: what came before is a summary now. While it runs, the user's reads in the color of a
  // reply at work and Agent Studio's own stays grey.
  import { CircleAlert, FoldVertical, RotateCcw } from '@lucide/svelte';
  import Spinner from './Spinner.svelte';
  import type { Message } from '$lib/domain';
  import { clock } from '$lib/clock';
  import { toolElapsed } from '$lib/activity';
  import { formatReplyTime } from '$lib/replies';
  import { compactionRow } from '$lib/compaction';

  let {
    message,
    problem,
    retry,
    retryDisabled = false,
  }: {
    message: Message;
    /** What stopped it, in the provider's words, where a usage limit did. */
    problem?: string;
    retry?: () => void;
    retryDisabled?: boolean;
  } = $props();
  const row = $derived(compactionRow(message, problem));
  const running = $derived(message.status === 'running');
  const started = $derived(Date.parse(message.createdAt));
  // When it ran, why where Agent Studio compacted the chat, the exact counts and how long it took.
  const title = $derived.by(() => {
    const date = new Date(message.createdAt);
    const lines = [
      Number.isNaN(date.getTime())
        ? ''
        : date.toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' }),
      message.idleCompact ? 'Compacted before the prompt cache expired' : '',
      row.before != null
        ? `${row.before.toLocaleString()} tokens before${row.after ? `, ${row.after.toLocaleString()} after` : ''}`
        : '',
      !running && message.durationMs != null ? `Took ${formatReplyTime(message.durationMs)}` : '',
    ];
    return lines.filter(Boolean).join('\n');
  });
</script>

<div
  class="compaction-row"
  class:live={running}
  class:idle={!!message.idleCompact}
  class:failed={row.failed}
  role="group"
  aria-label="Context compaction"
  {title}
>
  {#if running && !row.done}<Spinner size={13} />{:else if row.failed}<CircleAlert
      size={13}
      aria-hidden="true"
    />{:else}<FoldVertical size={13} aria-hidden="true" />{/if}
  <p>
    {row.label}{#if row.detail}<span class="detail">{` · ${row.detail}`}</span
      >{/if}{#if running && !row.done && Number.isFinite(started)}<span
        class="time"
        aria-hidden="true">{toolElapsed(Math.max(0, clock.now - started))}</span
      >{/if}
  </p>
  <span class="rule" aria-hidden="true"></span>
  {#if retry && !running}<button
      type="button"
      class="text-button"
      disabled={retryDisabled}
      onclick={retry}><RotateCcw size={13} aria-hidden="true" />Retry</button
    >{/if}
</div>

<style>
  /* In the reply column, below the avatars' own, as the chat's other notices are. */
  .compaction-row {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    padding-left: calc(var(--message-avatar-size) + var(--message-gap));
    color: var(--text-muted);
    font-size: var(--text-xs);
  }
  .compaction-row > :global(svg),
  .compaction-row > :global(.spinner) {
    flex: none;
  }
  p {
    min-width: 0;
    margin: 0;
    color: inherit;
    overflow-wrap: anywhere;
  }
  .detail,
  .time {
    font-variant-numeric: tabular-nums;
  }
  .time {
    margin-left: 7px;
  }
  .rule {
    flex: 1 1 0;
    min-width: 24px;
    height: 1px;
    background: var(--border);
  }
  .text-button {
    flex: none;
  }
  /* The user's compaction is a reply at work while it runs; Agent Studio's own stays grey
     (requested 2026-12-20, when work was green: "make the "live" compact back to green, only the auto
     idle compaction should be gray"). */
  .compaction-row.live:not(.idle) {
    color: var(--c-work);
  }
  .compaction-row.failed > p,
  .compaction-row.failed > :global(svg) {
    color: var(--danger);
  }
</style>
