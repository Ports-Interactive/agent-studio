<script module lang="ts">
  export const measures = {
    tabs: '#tabs .tabs',
    'tabs/week': '#tabs button:nth-child(2)',
    'tabs/month': '#tabs button:nth-child(3)',
    small: '#small .tabs',
  };
</script>

<script lang="ts">
  import { X } from '@lucide/svelte';
  import AccountMark from '$lib/components/AccountMark.svelte';
  import Spinner from '$lib/components/Spinner.svelte';
  let scope = $state('week');
  const scopes = ['Day', 'Week', 'Month'];
</script>

<div class="notice" data-measure="notice" style:top="0">
  <span>Fable 5.2 is new in the model list.</span>
  <button class="icon-button" aria-label="Dismiss"><X size={14} /></button>
</div>
<div class="error-banner" data-measure="error" style:top="60px">
  The relay did not answer.<button class="text-button">Try again</button>
</div>
<span
  class="connection-badge connected"
  data-measure="connected"
  style:left="24px"
  style:top="124px"><i></i>Connected</span
>
<span class="connection-badge" data-measure="offline" style:left="140px" style:top="124px"
  ><i></i>Offline</span
>
<span
  class="provider-icon"
  data-measure="provider"
  style:left="240px"
  style:top="112px"
  style:--provider-color="#d97757">A</span
>
<div data-measure="account" style:left="300px" style:top="118px">
  <AccountMark glyph="A" color="#c4e88c" />
</div>
<div data-measure="spinner" style:left="350px" style:top="122px" style:line-height="0">
  <Spinner size={18} />
</div>
<div id="tabs" style:left="24px" style:top="170px">
  <div class="tabs" role="tablist">
    {#each scopes as name (name)}<button
        role="tab"
        aria-selected={scope === name.toLowerCase()}
        onclick={() => (scope = name.toLowerCase())}>{name}</button
      >{/each}
  </div>
</div>
<div id="small" style:left="260px" style:top="170px">
  <div class="tabs small" role="tablist">
    {#each scopes as name (name)}<button role="tab" aria-selected={name === 'Day'}>{name}</button
      >{/each}
  </div>
</div>

<style>
  .notice,
  .error-banner {
    position: absolute;
    left: 0;
    width: 560px;
  }
  span:not(.notice *),
  div:not(.notice, .error-banner, .tabs) {
    position: absolute;
  }
  /* TimeReportDialog.svelte's tabs. */
  .tabs {
    display: flex;
    gap: 2px;
    padding: 2px;
    border-radius: var(--radius-md);
    background: var(--hover);
  }
  .tabs button {
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font-size: var(--text-sm);
    font-weight: 500;
    padding: 5px 12px;
  }
  .tabs.small button {
    font-size: var(--text-xs);
    padding: 3px 9px;
  }
  .tabs button[aria-selected='true'] {
    background: var(--surface-3);
    color: var(--text);
    box-shadow: var(--shadow-sm);
  }
</style>
