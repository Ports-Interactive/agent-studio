<script lang="ts">
  import { Plus, Settings, Trash2 } from '@lucide/svelte';
</script>

<div class="row" style:top="24px">
  <button class="primary" data-measure="primary">Send message</button>
  <button class="secondary" data-measure="secondary">Cancel</button>
  <button class="danger" data-measure="danger">Delete</button>
  <button class="text-button" data-measure="text">Show more</button>
</div>
<div class="row" style:top="88px">
  <button class="primary" data-measure="primary-icon"><Plus size={15} />New chat</button>
  <button class="secondary" data-measure="secondary-icon"><Settings size={15} />Settings</button>
  <button class="icon-button" aria-label="Settings" data-measure="icon"
    ><Settings size={17} /></button
  >
  <button class="icon-button" aria-label="Delete" data-measure="icon-two"
    ><Trash2 size={16} /></button
  >
</div>
<div class="row" style:top="152px">
  <button class="primary" disabled data-measure="primary-off">Send message</button>
  <button class="secondary" disabled data-measure="secondary-off">Cancel</button>
  <button class="danger" disabled data-measure="danger-off">Delete</button>
  <button class="icon-button" aria-label="Settings" disabled data-measure="icon-off"
    ><Settings size={17} /></button
  >
</div>

<style>
  .row {
    position: absolute;
    left: 24px;
    display: flex;
    align-items: center;
    gap: 17px;
  }
</style>
