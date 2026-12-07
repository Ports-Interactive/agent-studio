<script lang="ts">
  // Where a new chat in a git repository starts (docs/WORKTREES.md): the branch, and whether the
  // chat works in a worktree of its own or in the folder itself. One button in the composer's row,
  // where Claude's desktop app has Worktree, opens both: the branches, with Worktree below them.
  import { FolderGit2, GitBranch } from '@lucide/svelte';
  import { appearance } from '$lib/appearance.svelte';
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
  // Where the chat starts, named on hover: the branch, or the commit of a folder on none.
  const title = $derived(
    worktree
      ? `Worktree from ${branch ?? repository.commit}`
      : branch
        ? `Branch · ${branch}`
        : `Commit · ${repository.commit}`,
  );
  // Enter on a checkbox submits its form: here the composer's, which would send what is written.
  const sendNothing = (event: KeyboardEvent) => {
    if (event.key === 'Enter') event.preventDefault();
  };
</script>

<div class="branch-picker">
  <ChoicePicker
    label="Branch"
    heading="Find a branch"
    {title}
    searchable
    iconOnly
    accent={worktree || (!!branch && branch !== repository.current)}
    bind:open
    value={branch ?? ''}
    options={branches.map(({ name, worktree: folder }) => ({ id: name, name, title: folder }))}
    width={380 * appearance.textScale}
    asideWidth={96 * appearance.textScale}
    fallbackToFirst={false}
    placeholder={repository.commit}
    emptyMessage="No branches"
    {disabled}
    onchange={onbranch}
  >
    {#snippet icon()}{#if worktree}<FolderGit2 size={16} />{:else}<GitBranch
          size={16}
        />{/if}{/snippet}
    {#snippet optionAside(option)}{#if notes.get(option.id)}<span class="branch-note"
          >{notes.get(option.id)}</span
        >{/if}{/snippet}
    {#snippet footer()}<label class="checkbox worktree-choice"
        ><input
          type="checkbox"
          checked={worktree}
          {disabled}
          onchange={(event) => onworktree(event.currentTarget.checked)}
          onkeydown={sendNothing}
        />Worktree</label
      >{/snippet}
  </ChoicePicker>
</div>

<style>
  .branch-picker {
    flex-shrink: 0;
  }
  .branch-note {
    color: var(--text-muted);
    font-size: var(--text-xs);
    white-space: nowrap;
  }
  /* The whole row takes the click. */
  .worktree-choice {
    flex: 1;
    align-self: stretch;
  }
</style>
