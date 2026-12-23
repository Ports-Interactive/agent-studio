<script lang="ts">
  // The sidebar's foot of src/routes/+page.svelte with its gauge alone: at rest, while chats wait and
  // while one measures.
  import GaugeMark from '$lib/components/GaugeMark.svelte';
</script>

{#each [undefined, 'draining', 'open'] as phase, nth (nth)}
  <div class="sidebar-tools foot" style:top={`${24 + nth * 60}px`}>
    <button
      class="icon-button pc-button"
      class:pc-reserved={!!phase}
      class:measuring={phase === 'open'}
      aria-label="Reservations"
      data-measure={`gauge-${nth}`}
      ><GaugeMark size={17} reading={phase === 'open' ? 'measuring' : 'still'} /></button
    >
  </div>
{/each}

<style>
  .foot {
    position: absolute;
    left: 24px;
    width: 232px;
  }
</style>
