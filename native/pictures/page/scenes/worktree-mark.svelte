<script module lang="ts">
  export const measures = { worktree: '.composer-worktree', git: '.git', start: '.attachment-notice' };
</script>

<script lang="ts">
  import { FolderGit2 } from '@lucide/svelte';
  import GitIcon from '$lib/components/GitIcon.svelte';
</script>

<!-- The worktree a chat works in, the Git logo as calls show it, and a start under way. -->
<div style:position="absolute" style:left="24px" style:top="24px">
  <span class="composer-worktree" role="img" aria-label="Worktree · fix"
    ><FolderGit2 size={16} aria-hidden="true" /></span
  >
</div>
<div class="git" style:position="absolute" style:left="80px" style:top="24px">
  <GitIcon size={32} style="display: block" />
</div>
<div style:position="absolute" style:left="24px" style:top="64px">
  <p class="attachment-notice" role="status">
    Making the worktree…<button type="button" class="text-button">Cancel</button>
  </p>
</div>
