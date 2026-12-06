<script lang="ts">
  // Where a new chat in a git repository starts (docs/WORKTREES.md): the branch, and whether the
  // chat works in a worktree of its own or in the folder itself.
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

<div class="chat-setting branch-setting">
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
<div class="chat-setting worktree-setting">
  <button
    type="button"
    class="worktree-toggle"
    aria-label="Worktree"
    title="Worktree"
    aria-pressed={worktree}
    {disabled}
    onclick={() => onworktree(!worktree)}
    ><FolderGit2 size={16} aria-hidden="true" /><span class="worktree-label">Worktree</span></button
  >
</div>

<style>
  /* The toggle belongs to the branch beside it. */
  .chat-setting.worktree-setting {
    min-width: max-content;
  }
  .chat-setting.worktree-setting::before {
    content: none;
  }
  .branch-note {
    color: var(--text-muted);
    font-size: var(--text-xs);
    white-space: nowrap;
  }
  .worktree-toggle {
    flex-shrink: 0;
    min-height: var(--control-md);
    padding: 0 9px;
    gap: 7px;
    border-radius: var(--radius-md);
    color: var(--text-muted);
    font-size: var(--text-base);
    font-weight: 500;
  }
  .worktree-toggle:not(:disabled):hover {
    color: var(--text);
    background: var(--hover);
  }
  .worktree-toggle[aria-pressed='true'] {
    color: var(--accent-text);
    background: var(--accent-soft);
  }
  .worktree-toggle[aria-pressed='true']:not(:disabled):hover {
    color: var(--accent-hover);
    background: var(--accent-soft-hover);
  }
  /* A narrow chat keeps the icon alone; on a phone the settings scroll, with room for its name. */
  @container chat-area (max-width: 940px) {
    .worktree-label {
      display: none;
    }
  }
  @media (min-width: 651px) and (max-width: 760px) {
    .worktree-label {
      display: none;
    }
  }
  @media (max-width: 650px) {
    .worktree-toggle {
      min-height: 44px;
    }
  }
</style>
