<script module lang="ts">
  import { named } from '../history';
  export { ready } from '../history';
  export const measures = named(['rewind']);
</script>

<script lang="ts">
  import RewindDialog from '$lib/components/RewindDialog.svelte';
  import { props } from '../history';
  const { chat, close } = props('rewind');
</script>

<RewindDialog conversation={chat} {close} apply={async () => {}} />
