<script lang="ts">
  import { Mail } from '@lucide/svelte';
  import { untrack } from 'svelte';
  import type { SvelteSet } from 'svelte/reactivity';
  import type { PcMessage } from '$lib/pc-reservations';
  import {
    dropFrom,
    flightEnd,
    freshMessages,
    liftTo,
    messageFlight,
    type Flight,
  } from '$lib/sidebar-motion';

  // A message a chat sends another travels from its sender's row in the sidebar to its reader's,
  // along a faint arc, and lands on the envelope that marks the reader's row until its agent reads
  // it (requested 2026-12-06). Rows are reused in place as chats reorder, so the flight is drawn in
  // a layer of its own above the list, which only reads where the rows are. `flown` holds the
  // messages whose envelope their reader's row may show: those that landed, and those that never
  // flew (sent before this window heard of them, motion reduced, the list not shown).
  let { messages, flown }: { messages: PcMessage[]; flown: SvelteSet<number> } = $props();

  type Shown = Flight & { id: number; landed: boolean };
  // Raw: the keyframes go to the browser as they are, never through state proxies.
  let flights = $state.raw<Shown[]>([]);
  let layer = $state<HTMLDivElement>();
  const seen = new Set<number>();
  const easing = 'cubic-bezier(0.45, 0, 0.2, 1)';
  const arcFrames: Keyframe[] = [
    { opacity: 0 },
    { opacity: 0.55, offset: 0.2 },
    { opacity: 0.55, offset: 0.72 },
    { opacity: 0 },
  ];
  const rippleFrames: Keyframe[] = [
    { transform: 'scale(0.7)', opacity: 0.85 },
    { transform: 'scale(2.2)', opacity: 0 },
  ];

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
      if (flight) planned.push({ ...flight, id: message.id, landed: false });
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

  /** Where a message flies in this layer, from where its rows are now. */
  function plan(message: PcMessage): Flight | undefined {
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
    const rowOf = (id: string) =>
      sidebar.querySelector(`.conversation-item[data-conversation="${CSS.escape(id)}"]`);
    const span = (r: DOMRect) => ({ top: r.top - box.top, bottom: r.bottom - box.top });
    const senderRow = rowOf(message.from);
    const sender = rect(senderRow);
    const title = rect(senderRow?.querySelector(':scope > span'));
    const readerRow = rowOf(message.to);
    const reader = rect(readerRow);
    const mark = rect(readerRow?.querySelector('.conversation-mail'));
    // It leaves from the end of its sender's title, where an envelope would sit, clear of the
    // marks and time at the row's end.
    const from = flightEnd(
      sender && {
        x: (title ? title.right - 6 : sender.right - 18) - box.left,
        y: sender.top - box.top + sender.height / 2,
      },
      sender && span(sender),
      bounds,
    );
    const to = flightEnd(
      mark && {
        x: mark.left - box.left + mark.width / 2,
        y: mark.top - box.top + mark.height / 2,
      },
      reader && span(reader),
      bounds,
    );
    const start = from ?? (to?.shown ? dropFrom(to) : undefined);
    const end = to ?? (from?.shown ? liftTo(from) : undefined);
    return start && end ? messageFlight(start, end, 10) : undefined;
  }

  // Its envelope gives way to the reader's own as it lands, and the rest fades after it.
  function land(id: number) {
    flights = flights.map((f) => (f.id === id ? { ...f, landed: true } : f));
    flown.add(id);
    setTimeout(() => (flights = flights.filter((f) => f.id !== id)), 520);
  }

  function play(
    node: Element,
    options: {
      frames: Keyframe[];
      duration: number;
      delay?: number;
      easing?: string;
      fill?: FillMode;
      done?: () => void;
    },
  ) {
    const animation = node.animate(options.frames, {
      duration: options.duration,
      delay: options.delay ?? 0,
      easing: options.easing ?? easing,
      fill: options.fill ?? 'both',
    });
    if (options.done) animation.finished.then(options.done, () => {});
    return { destroy: () => animation.cancel() };
  }
</script>

<div class="message-flights" bind:this={layer} aria-hidden="true">
  {#each flights as flight (flight.id)}
    <svg
      class="flight-arc"
      use:play={{ frames: arcFrames, duration: flight.duration + 380, easing: 'linear' }}
      ><path d={flight.arc} /></svg
    >
    {#each [1, 2] as dot (dot)}
      <i
        class="flight-dot"
        class:far={dot === 2}
        use:play={{ frames: flight.trail, duration: flight.duration, delay: dot * 45 }}
      ></i>
    {/each}
    {#if !flight.landed}
      <i
        class="flight-mail"
        use:play={{ frames: flight.frames, duration: flight.duration, done: () => land(flight.id) }}
        ><Mail size={14} /></i
      >
    {/if}
    {#if flight.lands}
      <i
        class="flight-ripple"
        style:translate={`${flight.to.x}px ${flight.to.y}px`}
        use:play={{
          frames: rippleFrames,
          duration: 480,
          delay: flight.duration - 60,
          easing: 'cubic-bezier(0.2, 0, 0, 1)',
          // Unseen until the envelope lands: its first frame would ring the spot meanwhile.
          fill: 'forwards',
        }}
      ></i>
    {/if}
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
  .flight-arc {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: visible;
  }
  .flight-arc path {
    fill: none;
    stroke: var(--accent-strong);
    stroke-width: 1.25;
    stroke-dasharray: 1.5 4;
    stroke-linecap: round;
  }
  .flight-mail,
  .flight-dot,
  .flight-ripple {
    position: absolute;
    top: 0;
    left: 0;
  }
  /* The envelope keeps the sidebar's own surface around its lines, so it stays readable over
     the titles it passes. */
  .flight-mail {
    display: grid;
    place-items: center;
    width: 14px;
    height: 14px;
    color: var(--accent-strong);
    filter: drop-shadow(0 0 1.5px var(--bg-sidebar)) drop-shadow(0 0 1px var(--bg-sidebar));
  }
  .flight-mail :global(svg) {
    display: block;
  }
  /* Two dots trail it, each centred where the envelope was a moment before. */
  .flight-dot {
    width: 4px;
    height: 4px;
    margin: 5px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--accent-strong) 60%, transparent);
    opacity: 0;
  }
  .flight-dot.far {
    width: 3px;
    height: 3px;
    margin: 5.5px;
    background: color-mix(in srgb, var(--accent-strong) 35%, transparent);
  }
  .flight-ripple {
    width: 14px;
    height: 14px;
    margin: -7px 0 0 -7px;
    border: 1.5px solid var(--accent-strong);
    border-radius: 50%;
    opacity: 0;
  }
</style>
