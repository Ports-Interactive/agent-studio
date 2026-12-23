<script module lang="ts">
  import { named } from '../history';
  export { ready } from '../history';
  export const measures = named(['undo-files']);
</script>

<script lang="ts">
  import UndoFilesDialog from '$lib/components/UndoFilesDialog.svelte';
  import { props } from '../history';
  const { chat, close } = props('undo-checking');
</script>

<UndoFilesDialog
  conversationId={chat.id}
  runId={chat.messages[1].runId!}
  connectionId={chat.settings.connectionId}
  {close}
  prepare={async () => {}}
  applied={async () => {}}
/>
