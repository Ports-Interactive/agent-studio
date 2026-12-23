<script module lang="ts">
  const of = (part: string) => `#subagent-panel ${part}`;
  export const measures = {
    chat: '.chat-layout',
    'subagent-panel': '#subagent-panel',
    'subagent-panel/mark': of('.agent-mark'),
    'subagent-panel/meta': of('.meta'),
    'subagent-panel/close': of('[aria-label="Close sub-agent"]'),
    'subagent-panel/task': of('.task p'),
    'subagent-panel/result': of('.result .prose'),
    'subagent-panel/divider': '[role="separator"]',
    done: '[data-agent="done"]',
    failed: '[data-agent="failed"]',
    running: '[data-agent="running"]',
    aside: '[data-agent="aside"]',
  };
</script>

<script lang="ts">
  import SubagentPanel from '$lib/components/SubagentPanel.svelte';
  import type { Message } from '$lib/domain';
  import calls from '../../workspaces/subagents.json';

  let agent = $state<'done' | 'failed' | 'running' | 'aside'>(innerWidth < 1100 ? 'failed' : 'done');
  const message = $derived({
    id: 'reply',
    role: 'assistant',
    status: agent === 'done' || agent === 'failed' ? 'complete' : 'running',
    createdAt: '2026-12-22T14:59:00.000Z',
    blocks: [
      {
        type: 'activity',
        text: 'Sub-agents',
        tool: calls[agent === 'done' || agent === 'failed' ? 'done' : 'running'],
      },
    ],
  } as unknown as Message);
</script>

<div class="chat-workspace card-layout">
  <section class="chat-layout">
    {#each ['done', 'failed', 'running', 'aside'] as const as id}<button
        class="secondary"
        data-agent={id}
        onclick={() => (agent = id)}>{id}</button
      >{/each}
  </section>
  <SubagentPanel
    {message}
    agentId={agent}
    takeFocus={false}
    open={() => {}}
    close={() => {}}
  />
</div>

<style>
  .chat-workspace {
    position: absolute;
    inset: 0;
  }
  .chat-layout {
    align-items: flex-start;
    gap: 8px;
    padding: 24px;
  }
</style>
