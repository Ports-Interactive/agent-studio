<script module lang="ts">
  export const measures = {
    'compare-runs': '.compare-runs',
    'compare-add': '.compare-add',
    'run-Opus 5.6 · High': '.compare-choice:nth-child(1)',
    'compare-total': '.compare-total',
    'one-at-a-time': '.compare-options label',
  };
</script>

<script lang="ts">
  import CompareRuns, { type CompareChoice } from '$lib/components/CompareRuns.svelte';
  import { modelMark } from '$lib/model-marks';
  const opus = {
    label: 'Opus 5.6 · High',
    mark: modelMark('claude', 'Opus 5.6'),
    account: { name: 'Personal', color: 'var(--account-orange)' },
  };
  const astra = {
    label: 'GPT-6.3-Astra · Extra high · Fast',
    mark: modelMark('codex', 'GPT-6.3-Astra'),
    account: { name: 'Codex', color: 'var(--account-teal)' },
  };
  let choices = $state<CompareChoice[]>([{ id: 'opus', count: 1, ...opus }]);
  let oneAtATime = $state(false);
</script>

<div style:position="absolute" style:left="24px" style:top="24px" style:width="560px">
  <CompareRuns
    {choices}
    next={astra}
    {oneAtATime}
    add={() => {
      const same = choices.find(({ id }) => id === 'astra');
      if (same) same.count++;
      else choices.push({ id: 'astra', count: 1, ...astra });
    }}
    count={(id, count) => {
      if (count) choices.find((choice) => choice.id === id)!.count = count;
      else choices = choices.filter((choice) => choice.id !== id);
    }}
    sequence={(value) => (oneAtATime = value)}
  />
</div>
