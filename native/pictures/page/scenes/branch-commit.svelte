<script module lang="ts">
  export const measures = {
    branch: '.picker-trigger',
    'branch/popover': '.picker-popover',
  };
</script>

<script lang="ts">
  import ChatStart from '$lib/components/ChatStart.svelte';
  const repository = {
    repository: true,
    commit: 'a1b2c3d',
    default: 'main',
    branches: [{ name: 'develop' }, { name: 'main' }],
  };
</script>

<div style:position="absolute" style:left="24px" style:top="24px">
  <ChatStart {repository} worktree={false} onbranch={() => {}} onworktree={() => {}} />
</div>
