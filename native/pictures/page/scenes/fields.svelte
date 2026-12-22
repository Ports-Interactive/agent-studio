<script module lang="ts">
  export const measures = {
    name: '#name input',
    empty: '#empty input',
    invalid: '#invalid input',
    stepper: '#stepper .stepper',
    unit: '#unit .stepper',
  };
</script>

<script lang="ts">
  import NumberStepper from '$lib/components/NumberStepper.svelte';
  let size = $state(13);
  let share = $state(100);
</script>

<div id="name" class="wide" style:top="24px"><input type="text" value="Agent Studio" /></div>
<div id="empty" class="wide" style:top="80px"><input type="text" placeholder="Search chats" /></div>
<div id="invalid" class="wide" style:top="136px">
  <input type="text" value="not a color" aria-invalid="true" />
</div>
<div id="stepper" style:top="24px" style:left="340px">
  <NumberStepper
    label="Interface size"
    value={size}
    least={11}
    most={20}
    onchange={(value) => (size = value)}
  />
</div>
<div id="unit" style:top="80px" style:left="340px">
  <NumberStepper
    label="Zoom"
    value={share}
    least={50}
    most={200}
    unit="%"
    onchange={(value) => (share = value)}
  />
</div>

<style>
  div {
    position: absolute;
    left: 24px;
  }
  .wide {
    width: 280px;
  }
</style>
