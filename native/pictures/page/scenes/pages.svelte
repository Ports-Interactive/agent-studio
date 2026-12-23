<script module lang="ts">
  const card = (id: string, at: string, ends: Record<string, string>) =>
    Object.fromEntries(
      Object.entries(ends).map(([part, selector]) => [`${id}/${part}`, `${at} ${selector}`]),
    );
  const [report, screen] = ['.published-card', '[aria-label="Saved screens"]'];
  export const measures = {
    'reply/pages': '.wide .response-extras',
    ...card('reply/pages/report', `.wide ${report}`, {
      open: '.screen-open',
      browser: '.published-browser',
    }),
    ...card('reply/pages/builds', `.wide ${screen}`, { open: '.screen-open' }),
    ...card('reply/pages/reply:0:1', '.wide .response-artifacts', {
      open: '.artifact-open',
      side: '.artifact-side',
    }),
    ...card('reply/artifact/dashboard', '.wide .artifact-placed', {
      open: '.artifact-open',
      side: '.artifact-side',
    }),
    'narrow/pages': '.narrow .response-extras',
    ...card('narrow/pages/report', `.narrow ${report}`, { open: '.screen-open' }),
    ...card('narrow/pages/builds', `.narrow ${screen}`, { open: '.screen-open' }),
    ...card('narrow/pages/narrow:0:1', '.narrow .response-artifacts', {
      open: '.artifact-open',
    }),
    writing: '.writing .artifact-open',
  };
</script>

<script lang="ts">
  import MessageView from '$lib/components/MessageView.svelte';
  import type { ChatSettings, Message } from '$lib/domain';

  const agent = {
    ...{ provider: 'claude', model: '', reasoning: '', instructions: '' },
  } as unknown as ChatSettings;
  const message = (id: string, artifacts: unknown[]) =>
    ({
      ...{ id, role: 'assistant', status: 'complete', createdAt: '2026-12-22T14:59:00.000Z' },
      blocks: [
        {
          type: 'markdown',
          text: '```html Named\n<p>It is a card already</p>\n```\n\n```svg\n<svg></svg>\n```',
        },
      ],
      artifacts,
      publishedArtifacts: [
        {
          ...{ id: 'report', revision: 1, title: 'Quarterly report' },
          url: 'https://claude.ai/code/artifact/00000000-0000-4000-8000-000000000001',
        },
      ],
      screens: [{ id: 'builds', revision: 1, title: 'Build status', environmentId: 'here' }],
    }) as unknown as Message;
  const shown = {
    ...{ id: 'dashboard', revision: 1, title: 'Dashboard of the week', language: 'html' },
    source: '<h1>KPIs</h1>',
  };
  const nothing = () => {};
</script>

{#each [{ name: 'wide', id: 'reply', artifacts: [shown] }, { name: 'narrow', id: 'narrow', artifacts: [] }] as { name, id, artifacts }}
  <div class="column {name}">
    <MessageView
      message={message(id, artifacts)}
      {agent}
      retry={nothing}
      openArtifact={nothing}
      openScreen={nothing}
      openPage={nothing}
    />
  </div>
{/each}
<div class="column writing">
  <div class="artifact-card artifact-writing">
    <span class="artifact-open"><span>Quarterly report</span><small>Writing · 1,204 lines</small></span>
  </div>
</div>

<style>
  .column {
    position: absolute;
    left: 24px;
  }
  .wide {
    top: 24px;
    width: 760px;
  }
  .narrow {
    top: 240px;
    width: 300px;
  }
  .writing {
    top: 520px;
    width: 420px;
  }
  /* The cards alone, without the rest of their reply. */
  .column :global(.message),
  .column :global(.message-content) {
    display: block;
    padding: 0;
    margin: 0;
    animation: none;
  }
  .column :global(.message > :not(.message-content)),
  .column :global(.message-content > :not(.response-extras, .artifact-placed)) {
    display: none;
  }
</style>
