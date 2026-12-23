<script module lang="ts">
  const cards = '.usage-cards > .usage-card';
  export const measures = {
    'usage/context': '.usage-chip:nth-child(1)',
    'usage/context/bar': '.usage-chip:nth-child(1) .usage-meter',
    usage: '.usage-panel',
    ...Object.fromEntries(
      ['five_hour', 'seven_day', 'fable-weekly'].flatMap((id, n) => [
        [`usage/${id}`, `[data-claude] .usage-chip:nth-child(${n + 2})`],
        [`usage/${id}/bar`, `[data-claude] .usage-chip:nth-child(${n + 2}) .usage-meter`],
        [`usage-details/${id}`, `[data-claude] ${cards}:nth-child(${n + 3})`],
        [`usage-details/${id}/bar`, `[data-claude] ${cards}:nth-child(${n + 3}) .usage-meter`],
      ]),
    ),
    ...Object.fromEntries(
      ['primary', 'secondary'].flatMap((id, n) => [
        [`usage/${id}`, `[data-codex] .usage-chip:nth-child(${n + 2})`],
        [`usage/${id}/bar`, `[data-codex] .usage-chip:nth-child(${n + 2}) .usage-meter`],
        [`usage-details/${id}`, `[data-codex] ${cards}:nth-child(${n + 3})`],
      ]),
    ),
    // Those that wait for a first reading are named by their kind.
    ...Object.fromEntries(
      ['five-hour', 'weekly'].flatMap((id, n) => [
        [`usage/${id}`, `[data-waits] .usage-chip:nth-child(${n + 2})`],
        [`usage/${id}/bar`, `[data-waits] .usage-chip:nth-child(${n + 2}) .usage-meter`],
      ]),
    ),
    'usage-details': '.usage-details',
    'usage-details/context': `${cards}:nth-child(1)`,
    'usage-details/context/bar': `${cards}:nth-child(1) .usage-meter`,
    'usage-details/compaction': `:is([data-claude], [data-codex]) ${cards}:nth-child(2)`,
    'usage-details/chat': ':is([data-claude], [data-codex]) .chat-spend',
    'usage-details/credits': '[data-codex] .credit-card',
    'compact-context': '.compaction-controls > button',
    'auto-compact': '.compaction-controls .choice-picker button',
  };
</script>

<script lang="ts">
  import UsagePanel from '$lib/components/UsagePanel.svelte';
  import type { ChatSettings } from '$lib/domain';
  import {
    accountOf,
    connections,
    errorOf,
    estimate,
    keys,
    loadingOf,
    modelOf,
    readingOf,
    workspace,
  } from '../usage';

  const chats = ['301', '302', '303', '304', '305', 'new'];
  const id = (chat: string) => `00000000-0000-4000-8000-${chat.padStart(12, '0')}`;
  let chat = $state('301');
  const conversation = $derived(workspace.conversations.find((known) => known.id === id(chat)));
  // What a new chat starts with.
  const fresh: ChatSettings = {
    ...{ provider: 'claude', model: 'opus', reasoning: '', instructions: '' },
    connectionId: connections[0],
  };
  const settings = $derived(conversation?.settings ?? fresh);
  const connection = $derived(settings.connectionId!);
  const snapshot = $derived(readingOf(settings));
  const error = $derived(errorOf(connection));
</script>

<div class="around" style:height="720px">
  {#each chats as choice, n (choice)}
    <button
      class="choice"
      data-measure={`show/${choice}`}
      aria-label={choice}
      tabindex="-1"
      style:left={`${20 + 20 * n}px`}
      onclick={() => (chat = choice)}
    ></button>
  {/each}
  <div
    class="composer-area"
    data-waits={loadingOf(connection) || undefined}
    data-claude={(settings.provider === 'claude' && !loadingOf(connection)) || undefined}
    data-codex={settings.provider === 'codex' || undefined}
  >
    <div class="box"></div>
    <UsagePanel
      canCompact={!!conversation && settings.provider !== 'gemini'}
      idleCompactTokens={conversation ? workspace.preferences.idleCompactTokens : undefined}
      {conversation}
      {settings}
      model={modelOf(settings)}
      {snapshot}
      chatLimitUse={conversation && estimate.byChat.get(conversation.id)}
      limitAccount={keys(connection, settings.provider).key}
      loading={!error && (!snapshot || !!snapshot.partial)}
      renewing={!error}
      {error}
      accountName={accountOf(connection).name}
      accountUnavailable={loadingOf(connection) && false}
    />
  </div>
</div>

<style>
  .around {
    position: relative;
    --chat-width: 800px;
  }
  .choice {
    position: absolute;
    top: 690px;
    width: 14px;
    height: 14px;
    background: var(--border);
  }
  .composer-area {
    position: absolute;
    left: 0;
    bottom: 59px;
    width: 880px;
  }
  .box {
    height: 60px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-2xl);
    background: var(--surface-1);
  }
</style>
