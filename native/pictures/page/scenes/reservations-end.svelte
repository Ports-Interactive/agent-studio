<script module lang="ts">
  export const measures = { reservations: '.pc-dialog' };
</script>

<script lang="ts">
  // The window on a busy day, for its end: the merge train and what waits for the next.
  import data from '../../workspaces/reservations-window.json';
  import ReservationsWindow from '../ReservationsWindow.svelte';
</script>

<ReservationsWindow day={data.now} />
