<script lang="ts">
  import WorkflowCanvas from '$lib/components/WorkflowCanvas.svelte';
  import type { Conversation } from '$lib/domain';
  import { graphIssues, readDefinition, readRun } from '$lib/workflow-model';
  import { definitionCards, missionCards, staticRunCards } from '$lib/workflow-view';
  import docs from '../../workspaces/workflows-graphs.json';

  type Chat = { title: string; does?: string };
  const chats = docs.chats as Record<string, Chat>;
  /** A chat as the cards read it: its title, and what its running reply does. */
  const conversation = (id: string) => {
    const chat = chats[id];
    if (!chat) return undefined;
    const block = {
      thinking: { type: 'reasoning', text: '' },
      writing: { type: 'markdown', text: '.' },
    };
    const reply = { role: 'assistant', status: 'running', blocks: [block[chat.does as 'writing']] };
    return { title: chat.title, messages: chat.does ? [reply] : [] } as unknown as Conversation;
  };
  const names = {
    computer: (id: string) => (docs.computers as Record<string, string>)[id] ?? '',
    account: (id?: string) => (docs.accounts as Record<string, string>)[id ?? ''] ?? '',
  };
  const definition = readDefinition(docs.definition)!;
  const graphs = {
    editor: definitionCards(definition.graph, graphIssues(definition.graph), names),
    run: staticRunCards(readRun(docs.run)!, conversation, names),
    ended: staticRunCards(readRun(docs.ended)!, conversation, names),
    mission: missionCards(readRun(docs.mission)!, conversation, names),
  };
</script>

<main>
  {#each Object.entries(graphs) as [name, graph] (name)}
    <div data-measure={name}>
      <WorkflowCanvas
        cards={graph.cards}
        links={graph.links}
        editable={name === 'editor'}
        select={() => {}}
        openChat={() => {}}
        openRun={() => {}}
        label={name}
      />
    </div>
  {/each}
</main>

<style>
  main {
    display: flex;
    gap: 12px;
    padding: 12px;
    background: var(--bg-sidebar);
  }
  div {
    display: flex;
    width: 460px;
    height: 760px;
  }
</style>
