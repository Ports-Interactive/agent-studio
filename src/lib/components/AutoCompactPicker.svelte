<script lang="ts">
  import ChoicePicker from './ChoicePicker.svelte';

  // An auto-compaction size: Automatic, which leaves it to the CLI, a preset, or any other size.
  let {
    label,
    tokens,
    disabled = false,
    sizeLabel = 'Auto-compaction tokens',
    change,
  }: {
    label: string;
    tokens?: number;
    disabled?: boolean;
    /** The name of the field a custom size is typed in. */
    sizeLabel?: string;
    change: (tokens?: number) => void;
  } = $props();
  let custom = $state(false);
  let size = $state<number | undefined>(200000);
  // A size set some other way stays a choice.
  const options = $derived([
    { id: 'auto', name: 'Automatic' },
    ...Array.from(new Set([100000, 200000, 500000, 1000000, ...(tokens ? [tokens] : [])]))
      .sort((a, b) => a - b)
      .map((n) => ({ id: String(n), name: `${n.toLocaleString()} tokens` })),
    { id: 'custom', name: 'Custom size…' },
  ]);
</script>

<ChoicePicker
  {label}
  field
  value={custom ? 'custom' : String(tokens ?? 'auto')}
  {options}
  {disabled}
  onchange={(value) => {
    custom = value === 'custom';
    if (!custom) change(value === 'auto' ? undefined : Number(value));
  }}
/>
{#if custom}
  <div class="custom-size">
    <input aria-label={sizeLabel} type="number" min="1" step="1" bind:value={size} {disabled} />
    <button
      type="button"
      class="button secondary small"
      disabled={disabled || !Number.isInteger(size) || !size || size < 1}
      onclick={() => {
        change(size);
        custom = false;
      }}>Apply</button
    >
  </div>
{/if}

<style>
  .custom-size {
    display: flex;
    gap: 6px;
  }
  input {
    min-width: 0;
    width: 100%;
  }
</style>
