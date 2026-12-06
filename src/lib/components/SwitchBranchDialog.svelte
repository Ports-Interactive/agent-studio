<script lang="ts">
  // Puts a new chat's folder on another branch when that is the reader's to decide: uncommitted
  // changes are in the way, or other chats work in the folder (docs/WORKTREES.md).
  import type { ChangesHandling, Switched } from '$lib/chat-worktrees';
  import type { ChatLocation } from '$lib/domain';
  import { switchBranch } from '$lib/transport';
  import ConnectionDialog from './ConnectionDialog.svelte';
  type Changes = Extract<Switched, { result: 'changes' }>;
  let {
    location,
    branch,
    current,
    working,
    changes,
    close,
  }: {
    location: ChatLocation;
    branch: string;
    /** The branch, or the commit, the folder is on. */
    current: string;
    /** How many other chats are replying in the folder. */
    working: number;
    /** What the folder has uncommitted, once that is in the way. */
    changes?: Changes;
    /** With what became of the switch, unless it was given up. */
    close: (switched?: Switched) => void;
  } = $props();
  let found = $state<Changes>();
  const held = $derived(found ?? changes);
  let discarding = $state(false);
  let busy = $state<ChangesHandling | 'switch'>();
  let error = $state('');
  async function go(handling?: ChangesHandling) {
    if (busy) return;
    busy = handling ?? 'switch';
    error = '';
    try {
      const switched = await switchBranch(location, branch, handling);
      if (switched.result === 'changes') found = switched;
      else close(switched);
    } catch (e) {
      error = String(e).replace(/^Error: /, '');
    } finally {
      busy = undefined;
    }
  }
</script>

<ConnectionDialog title={`Switch to ${branch}`} busy={!!busy} close={() => close()}>
  <div class="switch-branch" aria-busy={!!busy}>
    {#if discarding}<p>
        The uncommitted changes on <strong>{current}</strong> will be lost. This cannot be undone.
      </p>
    {:else}
      {#if held}<p>
          <strong>{current}</strong> has uncommitted changes in {held.files}
          {held.files === 1 ? 'file' : 'files'}{#if held.additions || held.deletions}
            <span class="lines"
              ><span class="added">+{held.additions}</span>
              <span class="removed">−{held.deletions}</span></span
            >{/if}
        </p>{/if}
      {#if working}<p>
          {working === 1 ? 'Another chat is' : `${working} other chats are`} working in this folder.
        </p>{/if}
    {/if}
    {#if error}<div class="error-banner" role="alert">{error}</div>{/if}
    <div class="dialog-actions">
      {#if discarding}<button
          type="button"
          class="secondary"
          disabled={!!busy}
          onclick={() => (discarding = false)}>Back</button
        ><button
          type="button"
          class="danger"
          disabled={!!busy}
          onclick={() => void go('discard')}
          >{busy ? 'Discarding…' : 'Discard changes'}</button
        >{:else}<button type="button" class="secondary" disabled={!!busy} onclick={() => close()}
          >Cancel</button
        >{#if held}<button
            type="button"
            class="secondary"
            disabled={!!busy}
            onclick={() => (discarding = true)}>Discard changes</button
          ><button
            type="button"
            class="secondary"
            disabled={!!busy}
            onclick={() => void go('commit')}
            >{busy === 'commit' ? 'Committing…' : 'Commit as WIP'}</button
          ><button type="button" class="primary" disabled={!!busy} onclick={() => void go('stash')}
            >{busy === 'stash' ? 'Stashing…' : 'Stash changes'}</button
          >{:else}<button type="button" class="primary" disabled={!!busy} onclick={() => void go()}
            >{busy ? 'Switching…' : 'Switch'}</button
          >{/if}{/if}
    </div>
  </div>
</ConnectionDialog>

<style>
  .switch-branch {
    display: grid;
    gap: 14px;
    overflow-wrap: anywhere;
  }
  .lines {
    margin-left: 6px;
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    white-space: nowrap;
  }
  .added {
    color: var(--diff-add-text);
  }
  .removed {
    color: var(--diff-remove-text);
  }
</style>
