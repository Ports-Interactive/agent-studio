<script module lang="ts">
  const card = (nth: number) => `.pc-dialog .resource:nth-of-type(${nth})`;
  export const measures = {
    reservations: '.pc-dialog',
    computer: card(1),
    builds: card(2),
    'computer/open': `${card(1)} .quiet-button`,
  };
</script>

<script lang="ts">
  import data from '../../workspaces/reservations-window.json';
  import ReservationsWindow from '../ReservationsWindow.svelte';
</script>

<ReservationsWindow day={data.now} />
