<script lang="ts">
  const pairs = [
    ['#ffffff', '#000000'],
    ['#ececee', '#111113'],
    ['#b4b4bb', '#111113'],
    ['#8b8b94', '#111113'],
    ['#65656e', '#111113'],
    ['#000000', '#ffffff'],
    ['#18181b', '#ffffff'],
    ['#6b6b76', '#ffffff'],
    ['#9d9da7', '#ffffff'],
    ['#c4eb8b', '#111113'],
    ['#ff0000', '#ffffff'],
    ['#0000ff', '#ffffff'],
    ['#ff00ff', '#000000'],
    ['#ff8000', '#000000'],
    ['#404040', '#ffffff'],
    ['#c0c0c0', '#000000'],
  ];
</script>

{#each pairs as [ink, paper], row}
  <div style:top="{row * 24}px" style:color={ink} style:background={paper}>
    Hamburgefonstiv 0123456789 quick brown foxes jumped, WAVY &amp; edgy glyphs
  </div>
{/each}

<style>
  div {
    position: absolute;
    left: 0;
    width: 640px;
    height: 24px;
    padding-left: 8px;
    font-size: 14px;
    line-height: 24px;
    white-space: nowrap;
  }
</style>
