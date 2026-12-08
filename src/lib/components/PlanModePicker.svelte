<script lang="ts">
  import { BookOpen } from '@lucide/svelte';
  import type { ChatSettings } from '$lib/domain';
  import ChoicePicker from './ChoicePicker.svelte';
  let {
    settings,
    disabled,
    iconOnly = false,
    change,
  }: {
    settings: ChatSettings;
    disabled: boolean;
    /** The icon alone, in the accent while Plan is on, as a toggle shows that it is. */
    iconOnly?: boolean;
    change: (settings: ChatSettings) => void;
  } = $props();
</script>

{#if settings.provider !== 'gemini'}
  <div class="mode-picker">
    <ChoicePicker
      label="Mode"
      value={settings.planMode ? 'plan' : 'build'}
      options={[
        { id: 'build', name: 'Build' },
        { id: 'plan', name: 'Plan' },
      ]}
      {disabled}
      {iconOnly}
      accent={iconOnly && !!settings.planMode}
      title={iconOnly ? `Mode · ${settings.planMode ? 'Plan' : 'Build'}` : undefined}
      onchange={(value) => change({ ...settings, planMode: value === 'plan' })}
    >
      {#snippet icon()}<BookOpen size={16} />{/snippet}
    </ChoicePicker>
  </div>
{/if}

<style>
  .mode-picker {
    flex-shrink: 0;
    min-width: 0;
  }
</style>
