<script lang="ts">
  import type { HTMLAttributes } from 'svelte/elements';
  import type { QuotaPace } from '$lib/pace';

  // How much of a limit is used beside what is expected by now, as every place draws it (picked
  // 2026-12-31 from four): one bar, gray up to where the two agree, and what lies between them in
  // the color of the pace, solid where too much is used and clear where there is room. Without a
  // pace, as of a reading that is only what it was, it stays gray. A new reading shows at once and
  // does not glide: one bar shows another account, or another limit, at the next choice, and a bar
  // on its way there would tell of neither.
  //
  // A chat's context beside them has the same bar (the owner: "the same height/visual as the limits
  // one for consistency"). Nothing is expected of it: it is gray, and all of it in its color once it
  // warns.
  let {
    used,
    pace,
    share = 0,
    large = false,
    named = false,
    ...rest
  }: {
    /** None while the account's first reading is awaited. */
    used: number | null;
    pace: Pick<QuotaPace, 'tone' | 'expectedPercent'>;
    /** The open chat's estimated part of what is used, a pattern over the end of that. */
    share?: number;
    /** As high as in a card of its own. */
    large?: boolean;
    /** Says what is expected at its place under the bar, which is a large one then. */
    named?: boolean;
  } & HTMLAttributes<HTMLSpanElement> = $props();
  const clamp = (value: number) => Math.max(0, Math.min(100, value));
  const mark = $derived(
    used == null || pace.expectedPercent == null ? null : clamp(pace.expectedPercent),
  );
  // A limit that is used up is one color to its end.
  const expected = $derived(used != null && used >= 100 ? null : mark);
  const full = $derived(clamp(used ?? 0));
</script>

{#snippet bar()}
  <span
    class={`limit-bar tone-${pace.tone}`}
    class:unmeasured={used == null}
    class:whole={expected == null && pace.tone !== 'muted'}
    class:large={large || named}
    {...rest}
  >
    {#if used != null}
      <i class="used" style:width={`${Math.min(full, expected ?? 100)}%`}></i>
      {#if expected != null && full > expected}<i
          class="over"
          style:left={`calc(${expected}% + 1.334px)`}
          style:width={`calc(${full - expected}% - 1.334px)`}
        ></i>{:else if expected != null}<i
          class="room"
          style:left={`${full}%`}
          style:width={`${expected - full}%`}
        ></i>{/if}
      {#if share > 0}<i
          class="chat-share"
          style:left={`${clamp(used - share)}%`}
          style:width={`${clamp(share)}%`}
        ></i>{/if}
    {/if}
  </span>
{/snippet}

{#if named}
  <span class="named">
    {@render bar()}
    {#if mark != null}<small
        style:left={`${mark}%`}
        style:translate={`${-mark}% 0`}
        aria-hidden="true">{Math.round(mark)}% expected</small
      >{/if}
  </span>
{:else}
  {@render bar()}
{/if}

<style>
  .limit-bar {
    display: block;
    position: relative;
    width: 100%;
    height: 5px;
    overflow: hidden;
    border-radius: var(--radius-full);
    background: var(--meter-track);
  }
  .limit-bar.unmeasured {
    background: repeating-linear-gradient(
      110deg,
      var(--meter-unmeasured) 0 4px,
      transparent 4px 8px
    );
  }
  i {
    position: absolute;
    top: 0;
    height: 100%;
    box-sizing: border-box;
  }
  .used {
    left: 0;
    background: var(--text-muted);
  }
  /* Used up, or what it warns of. */
  .whole .used,
  .over {
    background: var(--pace-ink);
  }
  /* However little is over, it is seen. */
  .over {
    min-width: 3px;
  }
  .room {
    min-width: 2px;
    border-right: 2px solid var(--pace-ink);
    background: color-mix(in srgb, var(--pace-ink) 32%, transparent);
  }
  /* The open chat's estimated part of what is used, a pattern over the end of it that keeps its
     color, whose key stands beside its value in the usage details. */
  .chat-share {
    min-width: 2px;
    background: repeating-linear-gradient(
      -45deg,
      var(--quota-share-stripe) 0 1.5px,
      transparent 1.5px 3.5px
    );
    pointer-events: none;
  }
  .named {
    display: block;
    position: relative;
    padding-bottom: 1.6em;
  }
  .large {
    height: 8px;
  }
  /* At its place under the bar, and as far along its own width as the place is along the bar's: so it
     is never outside, whatever the bar's width and the size of the text. */
  .named small {
    position: absolute;
    bottom: 0;
    color: var(--text-secondary);
    font-size: var(--text-xs);
    white-space: nowrap;
  }
</style>
