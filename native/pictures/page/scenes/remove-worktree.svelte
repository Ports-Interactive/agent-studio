<script module lang="ts">
  export const measures = {
    'remove-worktree': 'dialog[open]',
    cancel: '.dialog-actions .secondary',
    remove: '.dialog-actions .danger',
  };
</script>

<script lang="ts">
  import WorktreeDialog from '$lib/components/WorktreeDialog.svelte';
  import { onMount } from 'svelte';
  // One opened by hand shows no ring around its close button.
  onMount(() => (document.activeElement as HTMLElement)?.blur());
  import { played } from '$lib/transport';
  played.inspectWorktree = async () => ({ files: 1, commits: 2, kept: true });
  played.removeWorktree = async () => {
    throw 'Something still uses it.';
  };
</script>

<WorktreeDialog
  environmentId="win"
  id="w1"
  worktree={{ id: 'w1', folder: 'C:\\Projects\\studio', branch: 'agent-studio/fix-the-parser-1a2b3c' }}
  path={'C:\\Users\\someone\\AppData\\Local\\com.vinicius.agentstudio\\worktrees\\studio\\fix-the-parser-1a2b3c\\packages\\parser'}
  close={() => {}}
  prepare={async () => {}}
/>
