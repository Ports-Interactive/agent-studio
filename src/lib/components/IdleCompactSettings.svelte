<script lang="ts">
  import { FoldVertical } from '@lucide/svelte';
  import ChoicePicker from './ChoicePicker.svelte';
  import { compactTokens } from '$lib/usage';
  import { idleCompactSizes } from '$lib/idle-compact';

  // From which context an idle Claude chat this computer runs compacts before its prompt cache
  // expires (src/lib/idle-compact.ts), or never.
  let {
    tokens,
    save,
  }: {
    tokens?: number;
    save: (tokens: number | undefined) => Promise<void>;
  } = $props();
  let busy = $state(false);
  let error = $state('');
  // A size set some other way stays a choice.
  const options = $derived([
    { id: 'off', name: 'Off' },
    ...[...new Set([...idleCompactSizes, ...(tokens ? [tokens] : [])])]
      .sort((a, b) => a - b)
      .map((size) => ({ id: String(size), name: `From ${compactTokens(size)} tokens` })),
  ]);
  async function change(value: string) {
    busy = true;
    error = '';
    try {
      await save(value === 'off' ? undefined : Number(value));
    } catch (e) {
      error = String(e).replace(/^Error: /, '');
    } finally {
      busy = false;
    }
  }
</script>

<section aria-labelledby="idle-compact-heading">
  <h2 id="idle-compact-heading"><FoldVertical size={18} />Idle compaction</h2>
  <div class="field">
    <span>Compact idle Claude chats before their cache expires</span>
    <ChoicePicker
      label="Compact idle Claude chats before their cache expires"
      {options}
      value={tokens ? String(tokens) : 'off'}
      field
      disabled={busy}
      onchange={change}
    />
  </div>
  {#if error}<p role="alert">{error}</p>{/if}
</section>

<style>
  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .field {
    display: grid;
    gap: 6px;
    max-width: calc(360px * var(--text-scale));
    margin-top: 14px;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
</style>
