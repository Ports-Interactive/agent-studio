<script lang="ts">
  const sizes = ['2xs', 'xs', 'sm', 'base', 'md', 'lg', 'xl', '2xl', '3xl'];
  const weights = [400, 500, 600];
</script>

{#each sizes as size, row}
  {#each weights as weight, column}
    <span
      data-measure="{size}-{weight}"
      style:left="{16 + column * 230}px"
      style:top="{16 + row * 34}px"
      style:font-size="var(--text-{size})"
      style:font-weight={weight}>Agent Studio, 1 of 12</span
    >
  {/each}
{/each}

<style>
  span {
    position: absolute;
    white-space: nowrap;
  }
</style>
