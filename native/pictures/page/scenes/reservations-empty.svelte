<script module lang="ts">
  export const measures = { reservations: '.pc-dialog' };
</script>

<script lang="ts">
  import data from '../../workspaces/reservations-window.json';
  import ReservationsWindow from '../ReservationsWindow.svelte';
</script>

<ReservationsWindow day={data.empty} />
