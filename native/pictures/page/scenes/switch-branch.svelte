<script module lang="ts">
  export const measures = {
    'switch-branch': 'dialog[open]',
    cancel: '.dialog-actions:has(.primary) button:nth-child(1)',
    discards: '.dialog-actions:has(.primary) button:nth-child(2)',
    commit: '.dialog-actions:has(.primary) button:nth-child(3)',
    stash: '.dialog-actions .primary',
    discard: '.dialog-actions .danger',
  };
</script>

<script lang="ts">
  import SwitchBranchDialog from '$lib/components/SwitchBranchDialog.svelte';
  import { onMount } from 'svelte';
  // One opened by hand shows no ring around its close button.
  onMount(() => (document.activeElement as HTMLElement)?.blur());
  import { played } from '$lib/transport';
  played.switchBranch = async () => {
    throw 'Git: cannot lock the index';
  };
</script>

<SwitchBranchDialog
  location={{ computerId: 'pc', environmentId: 'win', path: 'C:\\Projects\\studio' }}
  branch="develop"
  current="main"
  working={0}
  changes={{ result: 'changes', files: 2, additions: 14, deletions: 3 }}
  close={() => {}}
/>
