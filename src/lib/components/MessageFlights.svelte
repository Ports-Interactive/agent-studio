<script lang="ts">
  import { untrack } from 'svelte';
  import type { SvelteSet } from 'svelte/reactivity';
  import type { PcMessage } from '$lib/pc-reservations';
  import {
    BAR_GAP,
    dropFrom,
    flightEnd,
    freshMessages,
    liftTo,
    SETTLE,
    wireFlight,
    wireRail,
    type Flight,
  } from '$lib/sidebar-motion';

  // A message a chat sends another travels from its sender's row in the sidebar to its reader's
  // as a wire drawn from one to the other, and lands where the envelope that marks the reader's
  // row until its agent reads it then shows (requested 2026-12-06). Rows are reused in place as
  // chats reorder, so the wire is drawn in a layer of its own above the list, which only reads
  // where the rows are. `flown` holds the messages whose envelope their reader's row may show:
  // those that landed, and those that never travelled (sent before this window heard of them,
  // motion reduced, the list not shown).
  let { messages, flown }: { messages: PcMessage[]; flown: SvelteSet<number> } = $props();

  type Shown = Flight & { id: number };
  // Raw: the keyframes go to the browser as they are, never through state proxies.
  let flights = $state.raw<Shown[]>([]);
  let layer = $state<HTMLDivElement>();
  const seen = new Set<number>();
  // Nothing to see: its end says when the message has reached its reader's row.
  const timerFrames: Keyframe[] = [{ opacity: 0 }, { opacity: 0 }];

  $effect(() => {
    const list = messages;
    untrack(() => launch(list));
  });

  function launch(list: PcMessage[]) {
    const fresh = freshMessages(list, seen, Date.now());
    const ids = new Set(list.map((m) => m.id));
    // A message read leaves the list for good.
    for (const id of [...seen]) if (!ids.has(id)) seen.delete(id);
    for (const id of [...flown]) if (!ids.has(id)) flown.delete(id);
    for (const id of ids) seen.add(id);
    const moving = canMove();
    const planned: Shown[] = [];
    for (const message of fresh) {
      const flight = moving ? plan(message) : undefined;
      if (flight) planned.push({ ...flight, id: message.id });
      else flown.add(message.id);
    }
    if (planned.length) flights = [...flights, ...planned];
  }

  function canMove() {
    if (!layer || document.hidden) return false;
    if (!matchMedia('(prefers-reduced-motion: no-preference)').matches) return false;
    // A sidebar folded away, as a phone's drawer is, shows nothing travel.
    const box = layer.getBoundingClientRect();
    return box.width > 0 && box.right > 0 && box.left < innerWidth;
  }

  /** How a message travels in this layer, from where its rows are now. */
  function plan(message: PcMessage): Shown | undefined {
    const sidebar = layer?.parentElement;
    const list = sidebar?.querySelector('.conversation-list');
    if (!layer || !sidebar || !list) return undefined;
    const box = layer.getBoundingClientRect();
    const area = list.getBoundingClientRect();
    const bounds = { top: area.top - box.top, bottom: area.bottom - box.top };
    // A row in a tab not shown has no box.
    const rect = (element: Element | null | undefined) => {
      const r = element?.getBoundingClientRect();
      return r && (r.width || r.height) ? r : undefined;
    };
    // The wire plugs into a chat's mark, the model and account its row starts with, and stops
    // short of the bar that marks the open chat's row, which it never crosses.
    const end = (id: string) => {
      const row = sidebar.querySelector(
        `.conversation-item[data-conversation="${CSS.escape(id)}"]`,
      );
      const r = rect(row);
      if (!row || !r) return undefined;
      const mark = rect(row.querySelector(':scope > .chat-uses'));
      const x = row.classList.contains('current')
        ? r.left - BAR_GAP
        : mark
          ? mark.left - 1
          : r.left + 5;
      const point = { x: x - box.left, y: r.top - box.top + r.height / 2 };
      const at = flightEnd(point, { top: r.top - box.top, bottom: r.bottom - box.top }, bounds);
      return at && { ...at, left: r.left - box.left };
    };
    const sender = end(message.from);
    const reader = end(message.to);
    const from = sender ?? (reader?.shown ? dropFrom(reader) : undefined);
    const to = reader ?? (sender?.shown ? liftTo(sender) : undefined);
    if (!from || !to) return undefined;
    const rail = wireRail([sender, reader].flatMap((e) => (e ? [e.left] : [])));
    const flight = wireFlight(from, to, rail);
    return flight && { ...flight, id: message.id };
  }

  // It reached its reader's row, whose envelope shows now; the rest of it goes after.
  function land(flight: Shown) {
    flown.add(flight.id);
    setTimeout(
      () => (flights = flights.filter((f) => f.id !== flight.id)),
      flight.total - flight.arrives + 40,
    );
  }

  function play(
    node: Element,
    options: { frames: Keyframe[]; duration: number; done?: () => void },
  ) {
    const animation = node.animate(options.frames, {
      duration: options.duration,
      easing: 'linear',
      fill: 'both',
    });
    if (options.done) animation.finished.then(options.done, () => {});
    return { destroy: () => animation.cancel() };
  }
</script>

<div class="message-flights" bind:this={layer} aria-hidden="true">
  {#each flights as flight (flight.id)}
    <i
      class="flight-timer"
      use:play={{ frames: timerFrames, duration: flight.arrives, done: () => land(flight) }}
    ></i>
    {#each flight.segments as segment, n (n)}
      <i
        class="wire-line"
        style:width={`${segment.width}px`}
        use:play={{ frames: segment.frames, duration: flight.total }}
      ></i>
    {/each}
    <i class="wire-head" use:play={{ frames: flight.head, duration: flight.arrives + SETTLE }}></i>
  {/each}
</div>

<style>
  .message-flights {
    position: absolute;
    inset: 0;
    z-index: 3;
    overflow: hidden;
    pointer-events: none;
    contain: strict;
  }
  .flight-timer {
    position: absolute;
    opacity: 0;
  }
  .wire-line,
  .wire-head {
    position: absolute;
    top: 0;
    left: 0;
  }
  /* The wire's straight parts, each drawn from its start by its transform. */
  .wire-line {
    height: 1.5px;
    margin-top: -0.75px;
    transform-origin: 0 50%;
    border-radius: 1px;
    background: var(--accent-strong);
    opacity: 0;
  }
  /* The bright point that leads it, with a soft glow. */
  .wire-head {
    width: 5px;
    height: 5px;
    margin: -2.5px 0 0 -2.5px;
    border-radius: 50%;
    background: var(--accent-strong);
    box-shadow: 0 0 6px 1.5px color-mix(in srgb, var(--accent-strong) 55%, transparent);
  }
</style>
