<script lang="ts">
  import { FoldVertical } from '@lucide/svelte';
  import AutoCompactPicker from './AutoCompactPicker.svelte';
  import {
    autoCompactAgents,
    type AutoCompactAgent,
    type AutoCompactDefaults,
  } from '$lib/auto-compact-defaults';

  // The auto-compaction size new Claude and Codex chats start with, on every device of the
  // workspace (src/lib/auto-compact-defaults.ts).
  let {
    defaults,
    save,
  }: {
    defaults?: AutoCompactDefaults;
    save: (agent: AutoCompactAgent, tokens: number | undefined) => Promise<void>;
  } = $props();
  const names: Record<AutoCompactAgent, string> = { claude: 'Claude', codex: 'Codex' };
  let busy = $state(false);
  let error = $state('');
  async function change(agent: AutoCompactAgent, tokens: number | undefined) {
    busy = true;
    error = '';
    try {
      await save(agent, tokens);
    } catch (e) {
      error = String(e).replace(/^Error: /, '');
    } finally {
      busy = false;
    }
  }
</script>

<section aria-labelledby="auto-compact-heading">
  <h2 id="auto-compact-heading"><FoldVertical size={18} />Auto-compaction</h2>
  <div class="fields">
    {#each autoCompactAgents as agent (agent)}
      <div class="field">
        <span>New {names[agent]} chats</span>
        <AutoCompactPicker
          label={`New ${names[agent]} chats`}
          sizeLabel={`${names[agent]} auto-compaction tokens`}
          tokens={defaults?.[agent]}
          disabled={busy}
          change={(tokens) => void change(agent, tokens)}
        />
      </div>
    {/each}
  </div>
  {#if error}<p role="alert">{error}</p>{/if}
</section>

<style>
  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .fields {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(220px * var(--text-scale)), 1fr));
    gap: 14px;
    max-width: calc(560px * var(--text-scale));
    margin-top: 14px;
  }
  .field {
    display: grid;
    align-content: start;
    gap: 6px;
    min-width: 0;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
</style>
