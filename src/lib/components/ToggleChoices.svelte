<script lang="ts" generics="Id extends string">
  // Any number of a few choices at once, each of them on or off by itself. Where one alone is
  // chosen, it is a SegmentedChoice's.
  let {
    options,
    value,
    label,
    onchange,
  }: {
    options: { id: Id; name: string }[];
    value: readonly Id[];
    label: string;
    onchange: (value: Id[]) => void;
  } = $props();

  const turn = (id: Id) =>
    onchange(
      options
        .map((option) => option.id)
        .filter((each) => (each === id ? !value.includes(id) : value.includes(each))),
    );
</script>

<div class="toggles" role="group" aria-label={label}>
  {#each options as option (option.id)}
    <button
      type="button"
      aria-pressed={value.includes(option.id)}
      onclick={() => turn(option.id)}>{option.name}</button
    >
  {/each}
</div>

<style>
  .toggles {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  button {
    min-height: calc(28px * var(--control-scale));
    padding: 3px 10px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: var(--hover);
    color: var(--text-secondary);
    font-size: var(--text-sm);
    white-space: nowrap;
  }
  button:hover {
    background: var(--active);
    color: var(--text);
  }
  button[aria-pressed='true'] {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  @media (max-width: 650px) {
    button {
      min-height: 38px;
    }
  }
</style>
