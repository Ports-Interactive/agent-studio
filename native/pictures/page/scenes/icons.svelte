<!-- Icons of the sizes in use, each from a whole pixel of the display on and from between two. -->
<script lang="ts">
  import { Laptop, Settings } from '@lucide/svelte';

  const sizes = [11, 12, 13, 14, 15, 16, 17, 18, 20];
  const places = [0, 1, 2, 3, 4, 5];
</script>

{#each sizes as size, row}
  {#each places as place}
    {@const Icon = place % 2 ? Laptop : Settings}
    <span
      data-measure="{size} at {place}"
      style:left="{24 + place * 40 + place / 6}px"
      style:top="{12 + row * 28 + place / 6}px"><Icon {size} /></span
    >
  {/each}
{/each}

<style>
  span {
    position: absolute;
    display: flex;
    color: var(--text);
  }
</style>
