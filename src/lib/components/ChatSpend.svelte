<script lang="ts">
  import type { Conversation } from '$lib/domain';
  import { chatSpend, money } from '$lib/spend';
  import { limitRows, type LimitTotal } from '$lib/limit-use';
  let {
    conversation,
    limits = [],
  }: {
    conversation: Conversation;
    /** How much of each limit the chat's replies used, estimated. */
    limits?: LimitTotal[];
  } = $props();
  const spend = $derived(chatSpend(conversation));
</script>

<section class="chat-spend" aria-label="Chat usage and spend">
  <div class="heading">
    <span>This chat</span>{#if spend.partial}<small>Incomplete readings</small>{/if}
  </div>
  <dl>
    <div>
      <dt>Input tokens</dt>
      <dd>{spend.input?.toLocaleString() ?? 'Not reported'}</dd>
    </div>
    <div>
      <dt>Output tokens</dt>
      <dd>{spend.output?.toLocaleString() ?? 'Not reported'}</dd>
    </div>
    <div>
      <dt>Estimated cost (USD)</dt>
      <dd>{money(spend.cost)}</dd>
    </div>
    {#if conversation.settings.provider === 'codex'}<div>
        <dt>Estimated credits</dt>
        <dd>
          {spend.credits?.toLocaleString(undefined, { maximumFractionDigits: 6 }) ?? 'Not reported'}
        </dd>
      </div>{/if}
    {#each limitRows(limits) as row (row.key)}<div>
        <dt>{row.label}</dt>
        <dd title={row.title}>{row.value}</dd>
      </div>{/each}
  </dl>
</section>

<style>
  section {
    margin: 8px 0;
    padding: 12px 13px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--hover);
    min-width: 0;
  }
  .heading {
    display: flex;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 6px;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
  }
  small {
    color: var(--warning);
    font-size: var(--text-xs);
  }
  dt {
    color: var(--text-muted);
  }
  dl {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(140px * var(--text-scale), 100%), 1fr));
    gap: 10px 16px;
    margin: 10px 0;
    font-size: var(--text-xs);
  }
  dd {
    margin: 3px 0 0;
    color: var(--text);
    font-size: var(--text-base);
    font-weight: 500;
    overflow-wrap: anywhere;
    font-variant-numeric: tabular-nums;
  }
</style>
