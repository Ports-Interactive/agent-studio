<script lang="ts">
  import { onMount } from 'svelte';
  import { FolderGit2 } from '@lucide/svelte';
  import FolderBrowser from './FolderBrowser.svelte';
  import type { Environment } from '$lib/fleet';
  import {
    getInstallation,
    listFolders,
    readWorktreeFolder,
    saveWorktreeFolder,
    type WorktreeFolder,
  } from '$lib/transport';

  let { moved }: { moved: () => void } = $props();
  // Where this computer keeps new worktrees of comparisons and chats, chosen on its own system
  // (src-tauri/core/src/worktrees.rs): a disk with room for them, since each is a whole checkout.
  let folder = $state<WorktreeFolder>();
  let here = $state<Environment>();
  let choosing = $state(false);
  let busy = $state(false);
  let error = $state('');
  onMount(() => {
    let disposed = false;
    Promise.all([readWorktreeFolder(), getInstallation()]).then(
      ([value, installation]) => {
        if (disposed) return;
        folder = value;
        here = {
          id: installation.id,
          computerId: installation.computerId,
          name: installation.name,
          platform: installation.platform,
        };
      },
      (e) => {
        if (!disposed) error = String(e);
      },
    );
    return () => {
      disposed = true;
    };
  });
  async function useDefault() {
    busy = true;
    error = '';
    try {
      folder = await saveWorktreeFolder(undefined);
      moved();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<section aria-labelledby="worktrees-heading">
  <h2 id="worktrees-heading"><FolderGit2 size={18} />Worktrees</h2>
  {#if folder}
    <div class="folder">
      <span class="path" title={folder.path}>{folder.path}</span>
      <div class="actions">
        <button class="secondary" disabled={busy || !here} onclick={() => (choosing = true)}
          >Change</button
        >
        {#if folder.chosen}<button class="secondary" disabled={busy} onclick={useDefault}
            >Default</button
          >{/if}
      </div>
    </div>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</section>
<!-- Outside the section, whose styles are Settings' own. -->
{#if choosing && here}
  <FolderBrowser
    computerId={here.computerId}
    computerName={here.name}
    environments={[here]}
    initialEnvironment={here.id}
    initialLocation={folder?.chosen
      ? { computerId: here.computerId, environmentId: here.id, path: folder.chosen }
      : undefined}
    browse={listFolders}
    choose={async (location) => {
      folder = await saveWorktreeFolder(location.path);
      error = '';
      moved();
    }}
    close={() => (choosing = false)}
  />
{/if}

<style>
  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .folder {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 14px;
    margin-top: 14px;
  }
  .path {
    min-width: 0;
    flex: 1 1 calc(240px * var(--text-scale));
    overflow: hidden;
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .actions {
    display: flex;
    gap: 8px;
  }
</style>
