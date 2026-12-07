<script lang="ts" generics="Id extends string | number">
  import type { Component } from 'svelte';
  import { radioStep } from '$lib/radio-keys';

  // A few choices side by side with one chosen, for a setting whose choices are worth seeing at
  // once; longer lists are a ChoicePicker's.
  let {
    options,
    value,
    label,
    onchange,
  }: {
    options: { id: Id; name: string; icon?: Component<{ size?: number }> }[];
    value: Id;
    label: string;
    onchange: (value: Id) => void;
  } = $props();
  let group: HTMLDivElement;
  const chosen = $derived(options.findIndex((option) => option.id === value));

  function move(event: KeyboardEvent) {
    const next = radioStep(event.key, chosen, options.length);
    if (next === undefined) return;
    event.preventDefault();
    onchange(options[next].id);
    group.querySelectorAll<HTMLElement>('[role="radio"]')[next]?.focus();
  }
</script>

<div class="segmented" role="radiogroup" aria-label={label} bind:this={group}>
  {#each options as option, index (option.id)}
    <button
      type="button"
      role="radio"
      aria-checked={index === chosen}
      tabindex={index === Math.max(0, chosen) ? 0 : -1}
      onclick={() => onchange(option.id)}
      onkeydown={move}
    >
      {#if option.icon}<option.icon size={14} />{/if}{option.name}
    </button>
  {/each}
</div>

<style>
  .segmented {
    display: inline-flex;
    gap: 2px;
    max-width: 100%;
    padding: 2px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--hover);
  }
  button {
    flex: 1 1 auto;
    min-width: 0;
    min-height: calc(26px * var(--control-scale));
    padding: 3px 10px;
    gap: 6px;
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    font-size: var(--text-sm);
    font-weight: 500;
    white-space: nowrap;
  }
  button:hover {
    color: var(--text);
  }
  button[aria-checked='true'] {
    background: var(--surface-3);
    color: var(--text);
    box-shadow:
      var(--shadow-sm),
      inset 0 0 0 1px var(--border);
  }
  @media (max-width: 650px) {
    button {
      min-height: 38px;
    }
  }
</style>
