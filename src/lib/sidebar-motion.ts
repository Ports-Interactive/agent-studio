import { cubicOut } from 'svelte/easing';
import type { TransitionConfig } from 'svelte/transition';
import type { Message } from './domain';
import type { PcMessage } from './pc-reservations';

/**
 * What the sidebar shows of agents at work (requested 2026-12-06: "add some animations to the side
 * menu while the agents are working ... when an agent sends a message to another agent, or a
 * animation/icon for when the chat is compacting"). Rows are reused in place as chats reorder, so
 * no row animates on its own: a compaction is a live mark that moves only while it runs, and a
 * message travels in a layer above the list (`MessageFlights.svelte`), from row to row.
 */

/** A running reply compacts its context now, as its own live row says (`compactionLabel`). */
export function compactingNow(reply: Message | undefined): boolean {
  return (
    reply?.status === 'running' && !!reply.compactions?.some((c) => c.status === 'running')
  );
}

/** The messages other chats sent each chat that its agent has not read yet, by reader. */
export function unreadByChat(messages: readonly PcMessage[]): Map<string, PcMessage[]> {
  const byChat = new Map<string, PcMessage[]>();
  for (const message of messages) {
    const list = byChat.get(message.to);
    if (list) list.push(message);
    else byChat.set(message.to, [message]);
  }
  return byChat;
}

/** What a row adds to its title and accessible name for the messages its agent has not read. */
export function unreadNote(unread: readonly PcMessage[], title: (id: string) => string) {
  if (!unread.length) return undefined;
  return unread.length === 1
    ? `Message from ${title(unread[0].from)}`
    : `${unread.length} messages from other chats`;
}

/** How long after it was sent a message still travels when a window first hears of it. */
export const FRESH_MS = 4000;

/** The messages a window has not shown travel yet, still fresh enough to travel now. */
export function freshMessages(
  messages: readonly PcMessage[],
  seen: ReadonlySet<number>,
  now: number,
): PcMessage[] {
  return messages.filter((m) => !seen.has(m.id) && now - m.sentAt < FRESH_MS);
}

/**
 * The chats whose envelope waits for a message still on its way: every message they have not
 * read is fresh and has not landed (`flown`). A chat holding one that landed keeps its envelope.
 */
export function arrivingMail(
  messages: readonly PcMessage[],
  flown: ReadonlySet<number>,
  now: number,
): Set<string> {
  const arriving = new Set<string>();
  const landed = new Set<string>();
  for (const m of messages)
    if (flown.has(m.id) || now - m.sentAt >= FRESH_MS) landed.add(m.to);
    else arriving.add(m.to);
  for (const chat of landed) arriving.delete(chat);
  return arriving;
}

/**
 * A row's envelope as its agent reads the message: it lifts and fades, opened. Rows are reused as
 * chats reorder, so the envelope sits in a block keyed by its chat, which this plays for only when
 * the envelope itself goes.
 */
export function mailRead(_node: Element): TransitionConfig {
  if (typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches)
    return { duration: 0 };
  return {
    duration: 360,
    easing: cubicOut,
    css: (t, u) =>
      `opacity: ${t}; transform: translateY(${(-7 * u).toFixed(2)}px) scale(${(1 + 0.3 * u).toFixed(3)})`,
  };
}

export interface Point {
  x: number;
  y: number;
}
/**
 * An end of a message's flight in the layer's coordinates, and whether it is on screen: an end
 * past the list's top or bottom edge is where the message enters or leaves, faded.
 */
export interface FlightEnd extends Point {
  shown: boolean;
}

export interface Flight {
  /** The envelope, centred on the path: from its sender, landing on its reader's mark. */
  frames: Keyframe[];
  /** The dots trailing it, the same path without its turn and growth. */
  trail: Keyframe[];
  /** The faint arc it follows, as an SVG path in the layer's coordinates. */
  arc: string;
  duration: number;
  /** It lands on its reader's mark, which shows once it does. */
  lands: boolean;
  /** Where it ends. */
  to: Point;
}

const clamp = (value: number, low: number, high: number) =>
  Math.min(high, Math.max(low, value));
const round = (value: number) => Math.round(value * 10) / 10;

/** How many points of its path a flight's keyframes sample. */
const SAMPLES = 24;

/**
 * A message's flight from its sender's row to its reader's: an arc bending over the rows' titles,
 * away from the marks at their ends, so it never covers the row it passes. It starts small at the
 * sender, grows on its way, banks into the curve and lands at its full size; an end that is off
 * screen fades it in or out at the list's edge. `left` is the leftmost the arc may bend to and
 * `size` the envelope's.
 */
export function messageFlight(
  from: FlightEnd,
  to: FlightEnd,
  left: number,
  size = 14,
): Flight | undefined {
  if (!from.shown && !to.shown) return undefined;
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const distance = Math.hypot(dx, dy);
  const bend = clamp(Math.abs(dy) * 0.35 + 18, 24, 96);
  const control = {
    x: Math.max(left, Math.min(from.x, to.x) - bend),
    y: (from.y + to.y) / 2,
  };
  const at = (t: number): Point => ({
    x: (1 - t) ** 2 * from.x + 2 * (1 - t) * t * control.x + t ** 2 * to.x,
    y: (1 - t) ** 2 * from.y + 2 * (1 - t) * t * control.y + t ** 2 * to.y,
  });
  const heading = (t: number): Point => ({
    x: 2 * (1 - t) * (control.x - from.x) + 2 * t * (to.x - control.x),
    y: 2 * (1 - t) * (control.y - from.y) + 2 * t * (to.y - control.y),
  });
  // Fades in as it leaves a row shown, or more slowly from the list's edge, and out at the edge
  // when its reader's row is off screen.
  const opacity = (t: number) => {
    const rise = from.shown ? 0.12 : 0.3;
    const fall = to.shown ? 1 : clamp((1 - t) / 0.3, 0, 1);
    return round(Math.min(clamp(t / rise, 0, 1), fall));
  };
  const half = size / 2;
  const frames: Keyframe[] = [];
  const trail: Keyframe[] = [];
  for (let i = 0; i <= SAMPLES; i++) {
    const t = i / SAMPLES;
    const point = at(t);
    const way = heading(t);
    const length = Math.hypot(way.x, way.y) || 1;
    // It banks into the curve on its way and is upright as it leaves and lands.
    const bank = round((way.x / length) * 18 * Math.sin(Math.PI * t));
    const scale = round(0.55 + 0.45 * t + 0.18 * Math.sin(Math.PI * t));
    const place = `translate(${round(point.x - half)}px, ${round(point.y - half)}px)`;
    frames.push({
      offset: t,
      opacity: opacity(t),
      transform: `${place} rotate(${bank}deg) scale(${scale})`,
    });
    trail.push({
      offset: t,
      opacity: round(opacity(t) * (t < 0.92 ? 1 : (1 - t) / 0.08)),
      transform: place,
    });
  }
  const duration = Math.round(clamp(480 + distance * 0.8, 560, 1100));
  const arc = `M ${round(from.x)} ${round(from.y)} Q ${round(control.x)} ${round(control.y)} ${round(to.x)} ${round(to.y)}`;
  return { frames, trail, arc, duration, lands: to.shown, to: { x: to.x, y: to.y } };
}

/**
 * Where an end of a flight lies in the layer: the point given when its row is on screen in the
 * list, else that point moved to the list's nearer edge, or nothing when its row is not shown at
 * all (its folder folded, another tab, no row).
 */
export function flightEnd(
  point: Point | undefined,
  row: { top: number; bottom: number } | undefined,
  list: { top: number; bottom: number },
): FlightEnd | undefined {
  if (!point || !row) return undefined;
  if (row.bottom <= list.top + 2) return { x: point.x, y: list.top, shown: false };
  if (row.top >= list.bottom - 2) return { x: point.x, y: list.bottom, shown: false };
  return { ...point, shown: true };
}

/**
 * Where a message enters when its sender has no row shown (a workflow's chat, a folded folder):
 * from just above its reader's mark, so it drops in.
 */
export function dropFrom(to: Point): FlightEnd {
  return { x: to.x - 10, y: to.y - 34, shown: false };
}
/** Where a message leaves when its reader has no row shown: up and over its sender's titles. */
export function liftTo(from: Point): FlightEnd {
  return { x: from.x - 30, y: from.y - 30, shown: false };
}
