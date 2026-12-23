<!-- Code in many languages, in columns, as 1.x colors it. -->
<script lang="ts">
  import cases from '../../src/text/highlight/cases.json';
  import Prose from './Prose.svelte';
  let { from }: { from: number } = $props();
  const fence = (at: number) => {
    const { language, code } = cases[at];
    return `\`\`\`\`${language}\n${code}\n\`\`\`\``;
  };
  const columns = [0, 1, 2].map((column) =>
    [0, 1, 2, 3].map((row) => fence(from + column * 4 + row)).join('\n\n'),
  );
</script>

{#each columns as text, column}
  <Prose id="column {column}" {text} left={16 + column * 616} width={600} />
{/each}
