<script lang="ts">
  import { Minus, Plus } from '@lucide/svelte';

  // A number to step or to type: the buttons and the arrow keys step it, and what is typed
  // applies once it is whole, on Enter or when the field is left.
  let {
    value,
    label,
    least,
    most,
    precision = 1,
    unit = '',
    step = (from, direction) =>
      direction > 0 ? Math.floor(from + 1e-6) + 1 : Math.ceil(from - 1e-6) - 1,
    onchange,
  }: {
    value: number;
    label: string;
    least: number;
    most: number;
    /** What a typed number is rounded to. */
    precision?: number;
    /** Written after the number, such as %. */
    unit?: string;
    /** Where a step up (1) or down (-1) goes; the next whole number unless told otherwise. */
    step?: (from: number, direction: 1 | -1) => number;
    onchange: (value: number) => void;
  } = $props();
  let typing = $state<string>();
  const tidy = (number: number) => Number(number.toFixed(4));
  const shown = $derived(`${tidy(value)}${unit}`);

  function change(next: number) {
    const within = tidy(Math.min(most, Math.max(least, next)));
    if (within !== value) onchange(within);
  }
  function stepBy(direction: 1 | -1) {
    typing = undefined;
    change(step(value, direction));
  }
  function apply() {
    const text = typing?.replace(unit, '').replace(',', '.').trim();
    typing = undefined;
    // Nothing typed, or not a number: the value stays.
    if (!text || !Number.isFinite(Number(text))) return;
    change(Math.round(Number(text) / precision) * precision);
  }
  function keys(event: KeyboardEvent) {
    if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
      event.preventDefault();
      stepBy(event.key === 'ArrowUp' ? 1 : -1);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      apply();
    } else if (event.key === 'Escape' && typing !== undefined) {
      event.preventDefault();
      event.stopPropagation();
      typing = undefined;
    }
  }
</script>

<div class="stepper" role="group" aria-label={label}>
  <button
    type="button"
    aria-label={`Decrease ${label.toLowerCase()}`}
    disabled={value <= least}
    onclick={() => stepBy(-1)}><Minus size={14} /></button
  >
  <input
    type="text"
    inputmode="decimal"
    role="spinbutton"
    autocomplete="off"
    aria-label={label}
    aria-valuenow={tidy(value)}
    aria-valuemin={least}
    aria-valuemax={most}
    aria-valuetext={shown}
    value={typing ?? shown}
    oninput={(event) => (typing = event.currentTarget.value)}
    onfocus={(event) => event.currentTarget.select()}
    onblur={apply}
    onkeydown={keys}
  />
  <button
    type="button"
    aria-label={`Increase ${label.toLowerCase()}`}
    disabled={value >= most}
    onclick={() => stepBy(1)}><Plus size={14} /></button
  >
</div>

<style>
  .stepper {
    display: inline-flex;
    flex-shrink: 0;
    align-items: stretch;
    height: var(--control-lg);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    background: var(--input-bg);
    transition:
      border-color var(--duration-fast) ease,
      box-shadow var(--duration-fast) ease;
  }
  .stepper:hover {
    border-color: var(--border-hover);
  }
  .stepper:has(input:focus-visible) {
    border-color: var(--accent-border);
    box-shadow: 0 0 0 3px var(--focus-glow);
  }
  button {
    flex-shrink: 0;
    width: calc(28px * var(--control-scale));
    padding: 0;
    border-radius: var(--radius-sm);
    color: var(--text-muted);
  }
  button:not(:disabled):hover {
    color: var(--text);
  }
  button:disabled {
    opacity: 0.35;
  }
  input,
  input:hover,
  input:focus-visible {
    width: calc(40px * var(--text-scale));
    padding: 0;
    border: 0;
    background: transparent;
    box-shadow: none;
    /* As a picker's, beside which the number stands. */
    line-height: normal;
    font-variant-numeric: tabular-nums;
    text-align: center;
  }
  @media (max-width: 650px) {
    .stepper {
      height: 44px;
    }
    button {
      width: 40px;
    }
    input,
    input:hover,
    input:focus-visible {
      width: 52px;
    }
  }
</style>
