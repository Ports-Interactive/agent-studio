<script lang="ts" module>
  import type { ModelMark } from '$lib/model-marks';
  import type { Standing } from '$lib/started-chats';
  import type { LimitWait } from '$lib/limit-resets';

  /** A chat a reply's agent started, as the reply shows it. */
  export type StartedCard = {
    id: string;
    title: string;
    standing: Standing;
    /** When its latest reply began. */
    since: number;
    /** The wait of one a usage limit stopped. */
    wait?: LimitWait;
    /** What it uses, as its sidebar row marks it. */
    mark: ModelMark;
    color?: string;
    label: string;
    open: () => void;
  };
</script>

<script lang="ts">
  import { MessageCircleQuestionMark } from '@lucide/svelte';
  import { toolElapsed } from '$lib/activity';
  import { clock } from '$lib/clock';
  import ChatUses from './ChatUses.svelte';
  import LimitMark from './LimitMark.svelte';

  // The chats a reply's agent started (src/lib/started-chats.ts), under the reply that did while that
  // runs: each opens its chat, which the sidebar lists under this one, and says how it stands
  // meanwhile. Once the reply ended the toolbar's Sub-chats alone list them.
  let { chats }: { chats: readonly StartedCard[] } = $props();
  const ended = {
    idle: '',
    complete: 'Finished',
    error: 'Failed',
    cancelled: 'Stopped',
    limited: 'Usage limit',
  };
  const said = ({ standing }: StartedCard) =>
    standing === 'working'
      ? 'working'
      : standing === 'asking'
        ? 'waiting for you'
        : ended[standing].toLowerCase();
</script>

<ul class="started-chats" aria-label="Started chats">
  {#each chats as chat (chat.id)}<li>
      <button
        class="secondary started-chat"
        data-started={chat.id}
        data-standing={chat.standing}
        aria-label={[chat.title, said(chat)].filter(Boolean).join(', ')}
        onclick={chat.open}
        ><ChatUses
          id={`started-uses-${chat.id}`}
          mark={chat.mark}
          color={chat.color}
          label={chat.label}
        /><span>{chat.title}</span>{#if chat.standing === 'asking'}<small class="asking"
            ><MessageCircleQuestionMark size={14} aria-hidden="true" />Waiting for you</small
          >{:else if chat.standing === 'working'}<small class="working"
            >{Number.isFinite(chat.since)
              ? toolElapsed(Math.max(0, clock.now - chat.since))
              : 'Working'}</small
          >{:else}<small class={chat.standing}
            >{#if chat.standing === 'limited'}<LimitMark wait={chat.wait} />{/if}{ended[
              chat.standing
            ]}</small
          >{/if}</button
      >
    </li>{/each}
</ul>

<style>
  .started-chats {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .started-chat {
    display: flex;
    align-items: center;
    justify-content: flex-start;
    gap: 10px;
    width: 100%;
    max-width: calc(460px * var(--text-scale));
    min-height: var(--control-lg);
    text-align: left;
  }
  .started-chat > span {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 5px;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 400;
  }
  .working {
    color: var(--accent-text);
    font-variant-numeric: tabular-nums;
  }
  .asking,
  .limited {
    color: var(--warning);
  }
  .error {
    color: var(--danger);
  }
</style>
