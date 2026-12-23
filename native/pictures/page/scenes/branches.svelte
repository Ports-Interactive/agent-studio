<script module lang="ts">
  export const measures = {
    branch: '.picker-trigger',
    'branch/popover': '.picker-popover',
    'branch/options/develop': '.picker-option[aria-label="develop"]',
    worktree: '.worktree-choice',
  };
</script>

<script lang="ts">
  import ChatStart from '$lib/components/ChatStart.svelte';
  import { startingBranch } from '$lib/chat-worktrees';
  const repository = {
    repository: true,
    current: 'main',
    default: 'main',
    branches: [
      { name: 'feature/search', remote: 'origin' },
      { name: 'develop' },
      { name: 'fix-login', worktree: 'C:\\Projects\\studio-login' },
      { name: 'main' },
      { name: 'release/a-name-that-takes-more-than-the-room-there-is-beside-its-note', remote: 'origin' },
    ],
  };
  let branch = $state<string>();
  let worktree = $state(false);
</script>

<div style:position="absolute" style:left="24px" style:top="24px">
  <ChatStart
    {repository}
    branch={startingBranch(repository, branch)}
    {worktree}
    onbranch={(chosen) => (branch = chosen)}
    onworktree={(apart) => (worktree = apart)}
  />
</div>
