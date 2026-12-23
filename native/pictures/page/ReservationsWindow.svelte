<script lang="ts">
  // The Reservations window as the app opens it, over one of the days of
  // ../workspaces/reservations-window.json.
  import ReservationsDialog from '$lib/components/ReservationsDialog.svelte';
  import { pcName, pcSnapshotSchema } from '$lib/pc-reservations';
  import data from '../workspaces/reservations-window.json';
  import { pretendPcHistory } from './transport';

  let { day }: { day: { state: object; history: unknown[] } } = $props();
  // svelte-ignore state_referenced_locally
  const { state, history } = day;
  pretendPcHistory(history);
  const now = pcSnapshotSchema.parse({ reservations: [], ...state });
  const chats = new Map(data.conversations.map(({ id, title }) => [id, title]));
</script>

<ReservationsDialog
  {...now}
  title={(id) => pcName(id, (id) => chats.get(id) ?? 'Another chat')}
  opens={(id) => chats.has(id)}
  open={() => {}}
  close={() => {}}
/>
