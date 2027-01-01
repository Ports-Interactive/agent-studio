<script lang="ts" module>
  import { appearance } from '$lib/appearance.svelte';

  /** The width of a bar's column, which holds its label, its share and how far off that is on one line. */
  const quotaColumn = () => Math.round(154 * appearance.textScale);
  /** The gap between columns, as `.quota-bars` draws it. */
  const quotaGap = 12;
  /** The room bars in `columns` columns take. */
  export const quotaBarsWidth = (columns: number) =>
    Math.max(0, columns * quotaColumn() + (columns - 1) * quotaGap);
</script>

<script lang="ts">
  import type { ProviderId } from '$lib/domain';
  import { clock } from '$lib/clock';
  import { limitTitle, paceWords, quotaPace, wholeShare } from '$lib/pace';
  import {
    isStale,
    limitSlot,
    visibleLimits,
    type LimitSlot,
    type UsageSnapshot,
  } from '$lib/usage';
  import LimitBar from './LimitBar.svelte';

  // An account's 5-hour and weekly limits as the compact bars below the composer draw them,
  // for a list of accounts such as the Agent picker: only those its reading reports, waiting as
  // Checking… while its first reading loads, in the places its last reading here filled, and as
  // last read, a reading this device kept from an earlier start included, while a newer one
  // loads. They sit in one row, each kind of limit in its column of the list (`columns`), so the
  // accounts line up.
  let {
    provider,
    snapshot,
    loading = false,
    failed = false,
    expected,
    columns,
  }: {
    provider: ProviderId;
    snapshot?: UsageSnapshot;
    loading?: boolean;
    /** No current reading can be had, so what is shown was only the last reported. */
    failed?: boolean;
    /** The kinds of limit the account's bars showed after its last reading on this device. */
    expected?: readonly LimitSlot[];
    /** The kinds of limit the list shows, in its columns' order; without them, the account's
     * own fill the row. */
    columns?: readonly LimitSlot[];
  } = $props();
  const limits = $derived.by(() => {
    const now = clock.now;
    // A reading that failed leaves none waiting while it is tried again.
    return visibleLimits(
      snapshot,
      { provider, model: '', reasoning: '', instructions: '' },
      loading && !failed,
      expected,
    ).map((window) => {
      // A reading of an account that can still be read stands, however old, until the newer one
      // the picker asks for arrives.
      const pace = quotaPace(window, snapshot, now, failed, !failed);
      const stale = !!snapshot && (failed || isStale(snapshot, window, now, !failed));
      return {
        ...window,
        slot: limitSlot(window),
        pace,
        title: window.usedPercent == null ? undefined : limitTitle(window, pace, now, stale),
      };
    });
  });
  const slots = $derived(columns ?? limits.map((window) => window.slot));
  // Without a limit to show it draws nothing, so the option keeps no room for one.
</script>

{#if limits.length}
  <span class="quota-bars" style:--columns={slots.length} style:--column={`${quotaColumn()}px`}>
    {#each limits as window (window.id)}
      <span
        class="quota-bar"
        class:weekly={window.slot === 'weekly'}
        data-slot={window.slot}
        style:grid-column={slots.indexOf(window.slot) + 1 || undefined}
        title={window.title}
      >
        <span class="usage-bar-heading"
          ><span class="quota-label">{window.label}</span><span class="usage-bar-value"
            ><!-- A limit without a share used only waits for the account's first reading. -->{#if window.usedPercent == null}<strong
                >Checking…</strong
              >{:else}<strong
                >{wholeShare(window.usedPercent)}%<span class="read-aloud">{' used'}</span></strong
              ><em class={`pace-words tone-${window.pace.tone}`}
                >{paceWords(window.usedPercent, window.pace)}</em
              >{/if}</span
          ></span
        >
        <LimitBar used={window.usedPercent} pace={window.pace} aria-hidden="true" />
      </span>
    {/each}
  </span>
{/if}

<style>
  /* One row, never more: columns as wide as a bar's line needs, narrower only when the list
     itself is. Then its name goes over its share, as in the strip under the message (styles.css). */
  .quota-bars {
    display: grid;
    grid-template-columns: repeat(var(--columns), minmax(0, var(--column)));
    gap: 12px;
    font-size: var(--text-xs);
    font-weight: 400;
  }
  .quota-bar {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 5px;
    min-width: 0;
  }
  .quota-bar .usage-bar-heading {
    min-width: 0;
    flex-wrap: nowrap;
    white-space: nowrap;
  }
  .quota-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-muted);
  }
  .quota-bar .usage-bar-value {
    flex-shrink: 0;
    flex-wrap: nowrap;
  }
  .quota-bar strong {
    color: var(--text-secondary);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }
</style>
