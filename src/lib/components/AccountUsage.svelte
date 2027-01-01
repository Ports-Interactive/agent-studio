<script lang="ts">
  import { onMount } from 'svelte';
  import Spinner from './Spinner.svelte';
  import type { ProviderId } from '$lib/domain';
  import { limitTitle, paceWords, quotaPace, wholeShare } from '$lib/pace';
  import {
    accountLimits,
    checkedLabel,
    isStale,
    percentage,
    resetLabel,
    resetTime,
    type UsageSnapshot,
  } from '$lib/usage';
  import LimitBar from './LimitBar.svelte';
  import CreditUsage from './CreditUsage.svelte';
  import AccountControls from './AccountControls.svelte';

  let {
    provider,
    connectionId,
    name,
    snapshot,
    loading,
    renewing = false,
    error,
    unavailable = '',
  }: {
    provider: ProviderId;
    connectionId?: string;
    name: string;
    snapshot?: UsageSnapshot;
    loading: boolean;
    /**
     * A newer reading of the account is under way or can be had, also while its check or its
     * computer has not answered yet, so its last one, however old, shows as it was read.
     */
    renewing?: boolean;
    error: string;
    unavailable?: string;
  } = $props();
  let now = $state(Date.now());
  onMount(() => {
    const timer = setInterval(() => (now = Date.now()), 15_000);
    return () => clearInterval(timer);
  });
  // Only the limits a reading reports show. Until the account's first reading, which a connected
  // account is about to have, the limits it may have wait as Checking…, though not while one
  // that failed is tried again.
  // An account that cannot be read now has only what it last reported.
  const failed = $derived(!!error || (!!unavailable && !renewing));
  const limits = $derived(
    accountLimits(snapshot, provider, !error && (loading || (!snapshot && !unavailable))).map(
      (window) => {
        const pace = quotaPace(window, snapshot, now, failed, renewing);
        const old = !!snapshot && (failed || isStale(snapshot, window, now, renewing));
        return { ...window, pace, old, says: limitTitle(window, pace, now, old) };
      },
    ),
  );
  const stale = $derived(!!snapshot && (failed || limits.some((window) => window.old)));
  const checked = $derived(snapshot ? new Date(snapshot.checkedAt * 1000) : null);
  const clamp = (value: number) => Math.max(0, Math.min(100, value));
</script>

<section class="account-usage" aria-label={`Usage for ${name}`} aria-busy={loading}>
  <div class="account-usage-heading">
    <span>Usage</span>
    <span class="reading-status" role="status" title={checked?.toLocaleString()}>
      {#if loading}<Spinner size={12} />{snapshot ? 'Updating…' : 'Checking usage…'}
      {:else if stale}Last reported
      {:else if snapshot}{checkedLabel(snapshot.checkedAt, now)}
      {:else}No reading yet{/if}
    </span>
  </div>
  {#if !unavailable || snapshot}
    <div class="account-limits">
      {#each limits as window (window.id)}
        <div class="account-limit" aria-label={`${window.label} usage`}>
          <div class="limit-heading">
            <span>{window.label}</span>
            {#if window.usedPercent == null}<strong>Checking…</strong>{:else}<strong
                >{wholeShare(window.usedPercent)}%</strong
              ><em class={`pace-words tone-${window.pace.tone}`}
                >{paceWords(window.usedPercent, window.pace)}</em
              >{/if}
          </div>
          <LimitBar
            used={window.usedPercent}
            pace={window.pace}
            named={window.usedPercent != null}
            role="progressbar"
            aria-label={`${window.label} limit used`}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={window.usedPercent == null ? undefined : clamp(window.usedPercent)}
            aria-valuetext={window.says}
            title={window.usedPercent == null ? undefined : window.says}
          />
          {#if window.usedPercent != null}<div class="limit-meta">
              <span
                title={resetTime(window.resetsAt)
                  ? new Date(resetTime(window.resetsAt)!).toLocaleString()
                  : undefined}>{resetLabel(window.resetsAt, now)}</span
              >
              {#if window.pace.allowance != null && window.pace.state !== 'used-up'}<span
                  title="Remaining share of the full limit available per hour or day until reset."
                  >Budget {percentage(window.pace.allowance)}/{window.pace.allowanceUnit}</span
                >{/if}
            </div>{/if}
        </div>
      {/each}
      <CreditUsage {provider} {snapshot} {loading} {stale} />
    </div>
  {/if}
  <AccountControls {provider} {connectionId} {name} {snapshot} disabled={!!unavailable} />
  {#if unavailable || error}<p class="usage-note" role="status">
      {unavailable || error}
    </p>
  {:else if !loading && snapshot && !snapshot.partial && !limits.length}<p class="usage-note">
      No limits reported.
    </p>{/if}
</section>

<style>
  .account-usage {
    min-width: 0;
    container-type: inline-size;
  }
  .account-usage-heading,
  .reading-status,
  .limit-heading,
  .limit-meta {
    display: flex;
    align-items: center;
  }
  .account-usage-heading {
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 12px;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
  }
  .reading-status {
    gap: 6px;
    font-size: var(--text-xs);
    font-weight: 400;
    color: var(--text-faint);
  }
  .account-limits {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 18px 28px;
  }
  .account-limit {
    min-width: 0;
  }
  .limit-heading {
    gap: 8px;
    margin-bottom: 8px;
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 500;
  }
  .limit-heading > span {
    flex: 1;
  }
  .limit-heading strong {
    color: var(--text);
    font-size: var(--text-sm);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }
  .limit-meta {
    justify-content: space-between;
    gap: 5px 12px;
    flex-wrap: wrap;
    margin-top: 8px;
    color: var(--text-muted);
    font-size: var(--text-xs);
    line-height: var(--leading-snug);
  }
  .usage-note {
    margin: 8px 0 0;
    color: var(--text-muted);
    font-size: var(--text-xs);
    line-height: var(--leading-normal);
    overflow-wrap: anywhere;
  }
  @container (max-width: 32.2em) {
    .account-limits {
      grid-template-columns: minmax(0, 1fr);
      gap: 16px;
    }
  }
</style>
