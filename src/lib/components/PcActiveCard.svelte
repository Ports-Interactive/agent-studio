<script lang="ts">
  import { Flag, Gauge, TriangleAlert } from '@lucide/svelte';
  import { toolElapsed } from '$lib/activity';
  import { clock } from '$lib/clock';
  import { pcTurnNote, type PcActive } from '$lib/pc-reservations';
  import { formatBytes } from '$lib/tool-output';
  import PcLabel from './PcLabel.svelte';
  import WorkMark from './WorkMark.svelte';
  let {
    items,
    title,
    opens,
    open,
    openReservations,
  }: {
    /** What the reply's chat has under way on this computer, each a section of the card. */
    items: PcActive[];
    /** A chat's title, or a repository's merge train where its id stands for a chat's. */
    title: (conversationId: string) => string;
    /** Whether a chat can be opened from here. */
    opens?: (conversationId: string) => boolean;
    open?: (conversationId: string) => void;
    /** Opens the Reservations window. */
    openReservations?: () => void;
  } = $props();
  const since = (at: number) => toolElapsed(Math.max(0, clock.now - at));
  const plain = (label: string) => label.replace(/`/g, '');
  const sentence = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);
</script>

{#snippet chat(id: string)}
  {#if open && opens?.(id) !== false}<button
      type="button"
      class="pc-chat"
      title={`Open ${title(id)}`}
      onclick={() => open?.(id)}>{title(id)}</button
    >{:else}<span>{title(id)}</span>{/if}
{/snippet}

<!-- What the reply has under way on this computer, at the end of its live work, once the wait for
     it ended (requested 2026-12-16: "add both the icon and the info card while running the thing
     (not just while waiting)"): what runs and since when, the memory set aside for it, and who
     waits for it. Quiet, where a wait's card is in the warning colour (PcHoldCard.svelte). -->
<div class="pc-active" role="group" aria-label="Under way on this computer">
  {#each items as item, index (item.id)}
    {@const note = item.turn ? pcTurnNote(item.turn, clock.now) : undefined}
    {@const stalled = item.turn?.stalledAt != null && item.turn.keptUntil == null}
    <div class="pc-active-item" data-kind={item.kind} role="group" aria-label={item.heading}>
      <div class="pc-active-head">
        {#if item.kind === 'measuring'}<Gauge
            size={16}
            aria-hidden="true"
          />{:else if item.kind === 'turn'}<Flag size={16} aria-hidden="true" />{:else}<WorkMark
            kind={item.kind}
            size={16}
            still
          />{/if}
        <strong>{item.heading}</strong>
        {#if item.since != null}<span class="pc-active-time" aria-label={`For ${since(item.since)}`}
            >{since(item.since)}</span
          >{/if}
        {#if index === 0 && openReservations}<button
            type="button"
            class="icon-button"
            title="Reservations"
            aria-label="Reservations"
            onclick={openReservations}><Gauge size={14} /></button
          >{/if}
      </div>
      {#if item.purpose}<p class="pc-active-what">{item.purpose}</p>{/if}
      {#if item.tasks.length}
        <ul>
          {#each item.tasks as task, index (index)}
            <li>
              <span class="pc-active-what" title={plain(task.label)}
                ><PcLabel text={task.label} short /></span
              >
              <!-- Alone, its memory is a fact below and its time the heading's. -->
              {#if item.tasks.length > 1 || item.kind === 'measuring'}
                {#if task.bytes != null}<span class="pc-meta">{formatBytes(task.bytes)}</span>{/if}
                <span class="pc-meta">{since(task.since)}</span>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
      {#if note}<p class="pc-active-note" class:stalled>
          {#if stalled}<TriangleAlert size={13} aria-hidden="true" />{/if}{sentence(note)}
        </p>{/if}
      {#if item.facts.length}
        <dl>
          {#each item.facts as fact (fact.label)}
            <div>
              <dt>{fact.label}</dt>
              <dd>
                {#if fact.chats}{#each fact.chats as id, index (id)}{index
                      ? ', '
                      : ''}{@render chat(id)}{/each}{:else if fact.value}<PcLabel
                    text={fact.value}
                  />{/if}
              </dd>
            </div>
          {/each}
        </dl>
      {/if}
    </div>
  {/each}
</div>

<style>
  .pc-active {
    display: grid;
    min-width: 0;
    margin: 4px 0 6px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface-1);
    color: var(--text);
    font-size: var(--text-sm);
    line-height: var(--leading-normal);
    animation: fade-in var(--duration) var(--ease-out);
  }
  .pc-active-item {
    display: grid;
    gap: 5px;
    min-width: 0;
    padding: 9px 13px 10px;
  }
  .pc-active-item + .pc-active-item {
    border-top: 1px solid var(--border);
  }
  .pc-active-head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    color: var(--accent-strong);
  }
  [data-kind='turn'] .pc-active-head {
    color: var(--text-muted);
  }
  .pc-active-head strong {
    min-width: 0;
    color: var(--text);
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .pc-active-time {
    flex: none;
    color: var(--accent-text);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }
  [data-kind='turn'] .pc-active-time {
    color: var(--text-muted);
  }
  .pc-active-head .icon-button {
    width: calc(24px * var(--control-scale));
    height: calc(24px * var(--control-scale));
    margin: -2px -5px -2px auto;
    color: var(--text-muted);
  }
  p,
  ul,
  dl,
  dd {
    margin: 0;
  }
  ul {
    display: grid;
    gap: 3px;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: baseline;
    gap: 10px;
    min-width: 0;
  }
  .pc-active-what {
    min-width: 0;
    color: var(--text-secondary);
    overflow-wrap: anywhere;
  }
  .pc-active-what :global(code) {
    color: var(--text-muted);
  }
  li .pc-active-what {
    flex: 1 1 auto;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pc-meta {
    flex: none;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }
  .pc-active-note {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--text-secondary);
  }
  .pc-active-note.stalled {
    color: var(--warning);
    font-weight: 600;
  }
  /* Facts run on one line and wrap, each its name then its value. */
  dl {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 16px;
    font-size: var(--text-xs);
  }
  dl div {
    display: flex;
    gap: 5px;
    min-width: 0;
  }
  dt {
    flex: none;
    color: var(--text-muted);
  }
  dd {
    min-width: 0;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }
  .pc-chat {
    display: inline;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text);
    font: inherit;
    text-align: start;
    text-decoration: underline;
    text-decoration-color: var(--border-strong);
    text-underline-offset: 2px;
    cursor: pointer;
  }
  .pc-chat:hover {
    text-decoration-color: currentColor;
  }
</style>
