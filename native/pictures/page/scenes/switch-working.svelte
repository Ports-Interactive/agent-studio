<script module lang="ts">
  export const measures = {
    'switch-branch': 'dialog[open]',
    switch: '.dialog-actions .primary',
  };
</script>

<script lang="ts">
  import SwitchBranchDialog from '$lib/components/SwitchBranchDialog.svelte';
  import { onMount } from 'svelte';
  // One opened by hand shows no ring around its close button.
  onMount(() => (document.activeElement as HTMLElement)?.blur());
</script>

<SwitchBranchDialog
  location={{ computerId: 'pc', environmentId: 'win', path: 'C:\\Projects\\studio' }}
  branch="develop"
  current="main"
  working={2}
  close={() => {}}
/>
