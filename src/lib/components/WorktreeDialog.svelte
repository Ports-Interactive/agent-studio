<script lang="ts">
  // Removes the git worktree of a chat that stays, which the chat's next message makes again
  // (docs/WORKTREES.md).
  import { onMount } from 'svelte';
  import { lostWork, type ChatWorktree, type HeldWork } from '$lib/chat-worktrees';
  import { inspectWorktree, removeWorktree } from '$lib/transport';
  import ConnectionDialog from './ConnectionDialog.svelte';
  let {
    environmentId,
    id,
    worktree,
    path,
    close,
    prepare,
  }: {
    environmentId: string;
    id: string;
    worktree: ChatWorktree;
    /** The folder the chat works in. */
    path: string;
    close: () => void;
    /** Lets go of what keeps the worktree busy, the chat's parked CLI. */
    prepare: () => Promise<void>;
  } = $props();
  let held = $state<HeldWork>();
  let busy = $state(false);
  let error = $state('');
  const lost = $derived(held ? lostWork(held) : '');
  onMount(() => {
    let disposed = false;
    void inspectWorktree(environmentId, id)
      .then((found) => {
        if (!disposed) held = found;
      })
      .catch((e) => {
        if (!disposed) error = String(e).replace(/^Error: /, '');
      });
    return () => {
      disposed = true;
    };
  });
  async function confirm() {
    if (busy || !held) return;
    busy = true;
    error = '';
    try {
      await prepare();
      await removeWorktree(environmentId, id, { discard: !!lost, forget: false });
      close();
    } catch (e) {
      error = String(e).replace(/^Error: /, '');
      // What it holds may have changed since it was read.
      held = await inspectWorktree(environmentId, id).catch(() => held);
    } finally {
      busy = false;
    }
  }
</script>

<ConnectionDialog title="Remove worktree" {busy} {close}>
  <form
    aria-busy={busy || !held}
    onsubmit={(event) => {
      event.preventDefault();
      void confirm();
    }}
  >
    <dl>
      <dt>Branch</dt>
      <dd>{worktree.branch}</dd>
      <dt>Folder</dt>
      <dd>{path}</dd>
    </dl>
    {#if lost}<p class="lost" role="alert">{lost} will be lost.</p>
    {:else if !held && !error}<p role="status">Checking the worktree…</p>
    {:else if held}<p>The chat's next message makes it again.</p>{/if}
    {#if error}<div class="error-banner" role="alert">{error}</div>{/if}
    <div class="dialog-actions">
      <button type="button" class="secondary" disabled={busy} onclick={close}>Cancel</button><button
        type="submit"
        class="danger"
        disabled={busy || !held}>{busy ? 'Removing…' : 'Remove'}</button
      >
    </div>
  </form>
</ConnectionDialog>

<style>
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 6px 14px;
    margin: 0;
    font-size: var(--text-sm);
  }
  dt {
    color: var(--text-muted);
  }
  dd {
    margin: 0;
    font-family: var(--font-mono);
    overflow-wrap: anywhere;
    user-select: text;
  }
  .lost {
    color: var(--warning);
  }
</style>
