<script lang="ts">
  import AccountUsage from '$lib/components/AccountUsage.svelte';
  import PoolUsage from '$lib/components/PoolUsage.svelte';
  import QuotaBars, { quotaBarsWidth } from '$lib/components/QuotaBars.svelte';
  import { limitSlot, limitSlots, visibleLimits } from '$lib/usage';
  import { onMount } from 'svelte';
  import { accountOf, connections, errorOf, loadingOf, poolReading, readingOf } from '../usage';

  const readings = connections.map(poolReading);
  const shown = new Set(
    readings.flatMap(({ provider, snapshot, loading, failed }) =>
      visibleLimits(
        snapshot,
        { provider, model: '', reasoning: '', instructions: '' },
        loading && !failed,
      ).map(limitSlot),
    ),
  );
  const columns = limitSlots.filter((slot) => shown.has(slot));
  // One of these fails once it is asked and one never answers, so what they used together stays as it
  // first showed.
  let asked = $state(false);
  onMount(() => {
    asked = true;
  });
  const claude = $derived(
    [readings[0], readings[2], readings[4]].map((one) => ({
      ...{ ...one, failed: asked && one.failed },
      pending: one.loading,
    })),
  );
  const usage = (connectionId: string) => {
    const { provider, name } = accountOf(connectionId);
    const error = errorOf(connectionId);
    return {
      ...{ connectionId, provider, name, error },
      snapshot: readingOf({ provider, model: '', connectionId }),
      loading: loadingOf(connectionId),
      renewing: !error,
    };
  };
</script>

<div class="list" data-measure="list" style:width={`${quotaBarsWidth(columns.length)}px`}>
  {#each readings as { connectionId, ...reading } (connectionId)}
    <div class="row"><QuotaBars {...reading} {columns} /></div>
  {/each}
</div>
<div class="together" data-measure="together">
  <PoolUsage provider="claude" readings={claude} />
</div>
<div class="cards" data-measure="cards">
  <div class="card flush">
    <PoolUsage provider="claude" readings={claude} columns label="Overall usage" />
  </div>
  <div class="card"><AccountUsage {...usage(connections[0])} /></div>
  <div class="card"><AccountUsage {...usage(connections[1])} /></div>
  <div class="card"><AccountUsage {...usage(connections[2])} /></div>
  <div class="card">
    <AccountUsage {...usage(connections[4])} unavailable="Sign in to read usage." />
  </div>
</div>

<style>
  .list,
  .together,
  .cards {
    position: absolute;
    left: 20px;
    top: 20px;
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .row {
    min-height: 30px;
  }
  .together {
    top: 300px;
    width: 320px;
  }
  .cards {
    left: 500px;
    width: 680px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .card {
    padding: 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
  }
  .flush {
    padding: 0;
  }
</style>
