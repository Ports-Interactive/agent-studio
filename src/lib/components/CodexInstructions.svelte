<script lang="ts">
  import { ScrollText } from '@lucide/svelte';
  import { codexInstructions, storedCodexInstructions } from '$lib/codex-instructions';
  let {
    value,
    save,
  }: {
    value?: string;
    save: (value: string | undefined, previous: string | undefined) => Promise<void>;
  } = $props();
  // The saved value this draft started from; another device's change replaces an
  // unedited draft and makes a stale save fail instead of overwriting it.
  let base = $state<string | undefined>();
  let draft = $state('');
  let busy = $state(false);
  let error = $state('');
  let feedback = $state('');
  let loaded = false;
  const dirty = $derived(draft !== codexInstructions({ codexInstructions: base }));
  const summary = $derived(
    [
      draft.trim() ? 'Custom instructions' : 'Off: Codex chats get no added instructions',
      `${draft.length.toLocaleString()} characters`,
      ...(dirty ? ['Unsaved changes'] : []),
    ].join(' · '),
  );
  $effect(() => {
    const incoming = value;
    if (loaded && (dirty || busy || incoming === base)) return;
    loaded = true;
    base = incoming;
    draft = codexInstructions({ codexInstructions: incoming });
  });
  async function store(next: string | undefined, message: string) {
    busy = true;
    error = '';
    feedback = '';
    try {
      await save(next, base);
      base = next;
      draft = codexInstructions({ codexInstructions: next });
      feedback = message;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
      // After a refused stale save, saving again deliberately replaces the newer value.
      base = value;
    } finally {
      busy = false;
    }
  }
</script>

<section aria-labelledby="codex-instructions-heading">
  <h2 id="codex-instructions-heading"><ScrollText size={18} />Codex chat instructions</h2>
  <textarea
    aria-label="Codex chat instructions"
    aria-describedby="codex-instructions-state"
    rows="6"
    disabled={busy}
    placeholder="No instructions are added to Codex chats."
    bind:value={draft}
    oninput={() => (feedback = '')}></textarea>
  <p id="codex-instructions-state" class="state">{summary}</p>
  <div class="actions">
    <button
      class="secondary"
      disabled={busy || !dirty}
      onclick={() =>
        store(
          storedCodexInstructions(draft),
          draft.trim()
            ? 'Saved for the next Codex reply.'
            : 'Codex chats get no added instructions.',
        )}>{busy ? 'Saving…' : 'Save Codex instructions'}</button
    >
    <button
      class="text-button"
      disabled={busy || (base === undefined && !draft)}
      onclick={() => store(undefined, 'Codex chats get no added instructions.')}>Clear</button
    >
  </div>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if feedback}<p role="status">{feedback}</p>{/if}
</section>

<style>
  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  textarea {
    font-family: inherit;
    display: block;
    margin-top: 12px;
  }
  .state {
    font-size: var(--text-sm);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    margin: 12px 0 0;
  }
</style>
