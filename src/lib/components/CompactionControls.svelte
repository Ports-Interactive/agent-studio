<script lang="ts">
  import AutoCompactPicker from './AutoCompactPicker.svelte';
  import type { ChatSettings } from '$lib/domain';
  let {
    settings,
    canCompact,
    compact,
    disabled,
    change,
  }: {
    settings: ChatSettings;
    canCompact: boolean;
    compact: () => void;
    disabled: boolean;
    change: (tokens?: number) => void;
  } = $props();
</script>

{#if settings.provider === 'claude' || settings.provider === 'codex'}
  <div class="compaction-controls">
    <button type="button" class="button secondary small" disabled={!canCompact} onclick={compact}
      >Compact context</button
    >
    <!-- Claude Code compacts below the window it is given, Codex at the limit it is given. -->
    <AutoCompactPicker
      label={settings.provider === 'claude'
        ? 'Claude auto-compaction window'
        : 'Codex auto-compaction limit'}
      tokens={settings.autoCompactTokens}
      {disabled}
      {change}
    />
  </div>
{/if}

<style>
  .compaction-controls {
    display: grid;
    gap: 8px;
  }
  .compaction-controls > button {
    justify-self: start;
  }
</style>
