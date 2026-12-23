<script module lang="ts">
  export const measures = {
    reservations: '.pc-dialog',
    'record-0': '.pc-dialog li:nth-child(1) button.row',
    'record-1': '.pc-dialog li:nth-child(2) button.row',
    'record-2': '.pc-dialog li:nth-child(3) button.row',
    'record-3': '.pc-dialog li:nth-child(4) button.row',
    earlier: '.pc-dialog .stepper .icon-button',
  };
</script>

<script lang="ts">
  import data from '../../workspaces/reservations-window.json';
  import ReservationsWindow from '../ReservationsWindow.svelte';
</script>

<ReservationsWindow day={data.past} />
