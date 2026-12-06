<script lang="ts">
  // Where a new chat in a git repository starts (docs/WORKTREES.md): the branch, and whether the
  // chat works in a worktree of its own or in the folder itself. They sit in the composer's row,
  // where Claude's desktop app has Worktree, so the toolbar above the chat keeps its own settings.
  import { FolderGit2, GitBranch } from '@lucide/svelte';
  import { listedBranches, type Repository } from '$lib/chat-worktrees';
  import ChoicePicker from './ChoicePicker.svelte';
  let {
    repository,
    branch,
    worktree,
    disabled = false,
    open = $bindable(false),
    onbranch,
    onworktree,
  }: {
    repository: Repository;
    /** The branch the chat starts from; none in a folder that is on none. */
    branch?: string;
    worktree: boolean;
    disabled?: boolean;
    open?: boolean;
    onbranch: (branch: string) => void;
    onworktree: (worktree: boolean) => void;
  } = $props();
  const branches = $derived(listedBranches(repository));
  const notes = $derived(
    new Map(
      branches.map((known) => [
        known.name,
        known.name === repository.current
          ? 'Current'
          : known.worktree
            ? 'Worktree'
            : (known.remote ?? ''),
      ]),
    ),
  );
</script>

<div class="branch-picker">
  <ChoicePicker
    label="Branch"
    heading="Find a branch"
    title={branch}
    searchable
    bind:open
    value={branch ?? ''}
    options={branches.map(({ name, worktree: folder }) => ({ id: name, name, title: folder }))}
    width={380}
    asideWidth={96}
    fallbackToFirst={false}
    placeholder={repository.commit}
    emptyMessage="No branches"
    {disabled}
    onchange={onbranch}
  >
    {#snippet icon()}<GitBranch size={16} />{/snippet}
    {#snippet optionAside(option)}{#if notes.get(option.id)}<span class="branch-note"
          >{notes.get(option.id)}</span
        >{/if}{/snippet}
  </ChoicePicker>
</div>
<button
  type="button"
  class="fast-toggle worktree-toggle"
  aria-label="Worktree"
  aria-pressed={worktree}
  {disabled}
  onclick={() => onworktree(!worktree)}
  ><FolderGit2 size={16} aria-hidden="true" /><span class="worktree-label">Worktree</span></button
>

<style>
  .branch-note {
    color: var(--text-muted);
    font-size: var(--text-xs);
    white-space: nowrap;
  }
  .worktree-toggle {
    flex-shrink: 0;
  }
  /* A narrow composer keeps the toggle's icon, as a phone's keeps Compare's. */
  @container chat-area (max-width: 880px) {
    .worktree-label {
      display: none;
    }
  }
  @media (max-width: 760px) {
    .worktree-label {
      display: none;
    }
  }
</style>
