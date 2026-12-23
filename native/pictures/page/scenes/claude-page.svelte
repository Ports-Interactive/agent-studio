<script module lang="ts">
  const of = (part: string) => `#claude-page-viewer ${part}`;
  export const measures = {
    chat: '.chat-layout',
    'claude-page-viewer': '#claude-page-viewer',
    'claude-page-viewer/reload': of('[aria-label="Reload"]'),
    'claude-page-viewer/browser': of('[aria-label="Open in browser"]'),
    'claude-page-viewer/turn': of('[aria-label^="Open in "][aria-label$="l"]'),
    'claude-page-viewer/close': of('[aria-label="Close artifact"]'),
    'claude-page-viewer/page': of('.page-slot'),
  };
</script>

<script lang="ts">
  import { accountColorValue } from '$lib/account-colors';
  import ClaudePageViewer from '$lib/components/ClaudePageViewer.svelte';

  let mode = $state<'modal' | 'panel'>('panel');
  const view = $derived({
    page: {
      id: '00000000-0000-4000-8000-000000000001',
      revision: 1,
      url: 'https://claude.ai/code/artifact/00000000-0000-4000-8000-000000000001',
      title: 'Quarterly report, checked',
    },
    ...{ version: 'reply:1', account: 'account', load: 'first', focus: false },
    mode,
  });
</script>

<div class="chat-workspace card-layout">
  <section class="chat-layout"></section>
  <ClaudePageViewer
    {view}
    accountName="Work"
    accountColor={accountColorValue('violet')}
    takeFocus={false}
    changeMode={(next) => (mode = next)}
    reload={() => {}}
    close={() => {}}
  />
</div>

<style>
  .chat-workspace {
    position: absolute;
    inset: 0;
  }
</style>
