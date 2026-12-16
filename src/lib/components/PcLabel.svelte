<script lang="ts">
  import { pcShortLabel } from '$lib/pc-reservations';
  // A call as the reservations broker names it: its description, then its command in backticks.
  // `short` on a single line, whose room goes to what the command runs.
  let { text, short = false }: { text: string; short?: boolean } = $props();
  const parts = $derived(
    (short ? pcShortLabel(text) : text)
      .split('`')
      .map((text, index) => ({ text, code: index % 2 === 1 })),
  );
</script>

{#each parts as part, index (index)}{#if part.code}<code>{part.text}</code
    >{:else}{part.text}{/if}{/each}

<style>
  code {
    font-family: var(--font-mono);
    font-size: var(--text-xs);
  }
</style>
