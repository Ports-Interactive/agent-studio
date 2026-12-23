<script module lang="ts">
  import { named } from '../history';
  export { ready } from '../history';
  export const measures = named(['import-chats', 'import', 'chat']);
</script>

<script lang="ts">
  import ImportChats from '$lib/components/ImportChats.svelte';
  import { props } from '../history';
  const { fleet, close } = props('import-reading');
</script>

<ImportChats {fleet} {close} save={async () => {}} open={() => {}} />
