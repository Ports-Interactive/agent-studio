import { cubicOut } from 'svelte/easing';
import type { TransitionConfig } from 'svelte/transition';
import type { Message } from './domain';
import type { PcMessage } from './pc-reservations';

/**
 * What the sidebar shows of agents at work (requested 2026-12-06: "add some animations to the side
 * menu while the agents are working ... when an agent sends a message to another agent, or a
 * animation/icon for when the chat is compacting"). Rows are reused in place as chats reorder, so
 * no row animates on its own: a compaction is a live mark that moves only while it runs, and a
 * message travels as a wire drawn in a layer above the list (`MessageFlights.svelte`), from row
 * to row.
 */

/** A running reply compacts its context now, as its own live row says (`compactionLabel`). */
export function compactingNow(reply: Message | undefined): boolean {
  return reply?.status === 'running' && !!reply.compactions?.some((c) => c.status === 'running');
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
 * An end of a message's wire in the layer's coordinates, and whether it is on screen: an end past
 * the list's top or bottom edge is where the wire enters or leaves, faded.
 */
export interface FlightEnd extends Point {
  shown: boolean;
}

/**
 * How a message travels: a wire drawn from its sender's row along a rail left of the rows and into
 * its reader's, led by a point; once in, it holds a moment and then runs into its reader. The user
 * chose it on 2026-12-06 from three ways shown side by side, after the envelope that first flew
 * between rows felt "a little childish".
 */
export interface Flight {
  /** Each straight part of the line: an element `width` long, drawn by its transform alone. */
  segments: { width: number; frames: Keyframe[] }[];
  /** The point that leads it, which dims as it plugs in. */
  head: Keyframe[];
  /** When it reaches its reader's row, whose envelope then shows, in ms from its start. */
  arrives: number;
  /** When the last of it has gone. */
  total: number;
  /** It reaches its reader's row on screen. */
  lands: boolean;
}

const clamp = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));
const round = (value: number) => Math.round(value * 10) / 10;
const fine = (value: number) => Math.round(value * 1000) / 1000;
const easeInOut = (t: number) => (t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2);
const easeIn = (t: number) => t ** 2;
const at = ({ x, y }: Point) => `translate(${round(x)}px, ${round(y)}px)`;

/** How many points of its path the leading point's keyframes sample. */
const SAMPLES = 24;
/** How long the leading point takes to fade once it plugs in. */
export const SETTLE = 180;
/** How thick the line is, which its parts overlap by at each corner. */
const LINE = 1.5;
/** How long it holds once in, before it runs into its reader. */
const HOLD = 240;
/**
 * How far left of the rows it joins its rail runs, clear of the bar that marks the open chat's
 * row (requested 2026-12-06: a rail down the rows' own edge "overlaps with the selected effect").
 */
export const RAIL_GAP = 6;
/** How far short of the open chat's bar the wire stops, where other rows take it to their mark. */
export const BAR_GAP = 3;

/** Where the rail runs for rows whose left edges are given, never past `edge`. */
export function wireRail(lefts: readonly number[], edge = 2): number {
  return lefts.length ? Math.max(edge, Math.min(...lefts) - RAIL_GAP) : edge;
}

/** It fades in as it leaves a row shown, more slowly from the list's edge, and out at the edge. */
function fading(from: { shown: boolean }, to: { shown: boolean }) {
  const rise = from.shown ? 0.1 : 0.3;
  return (t: number) => Math.min(clamp(t / rise, 0, 1), to.shown ? 1 : clamp((1 - t) / 0.3, 0, 1));
}

/**
 * The wire from its sender's end into its reader's: out to the rail at `rail`, along it and in,
 * drawn by a leading point that eases off as it plugs in; once in, it holds and then runs into
 * its reader. An end off screen is where the rail meets the list's edge.
 */
export function wireFlight(from: FlightEnd, to: FlightEnd, rail: number): Flight | undefined {
  if (!from.shown && !to.shown) return undefined;
  const corners: Point[] = [
    ...(from.shown ? [{ x: from.x, y: from.y }] : []),
    { x: rail, y: from.y },
    { x: rail, y: to.y },
    ...(to.shown ? [{ x: to.x, y: to.y }] : []),
  ];
  const legs: { from: Point; dx: number; dy: number; start: number; length: number }[] = [];
  let length = 0;
  for (const [i, corner] of corners.entries()) {
    const last = corners[i - 1];
    if (!last) continue;
    const dx = corner.x - last.x;
    const dy = corner.y - last.y;
    const span = Math.hypot(dx, dy);
    if (span < 0.5) continue;
    legs.push({ from: last, dx: dx / span, dy: dy / span, start: length, length: span });
    length += span;
  }
  if (!legs.length) return undefined;
  const pointAt = (s: number): Point => {
    const leg = legs.find((l) => s <= l.start + l.length) ?? legs.at(-1)!;
    const along = clamp(s - leg.start, 0, leg.length);
    return { x: leg.from.x + leg.dx * along, y: leg.from.y + leg.dy * along };
  };
  const arrives = Math.round(clamp(260 + length * 0.9, 340, 820));
  const retract = Math.round(clamp(200 + length * 0.4, 240, 480));
  const total = arrives + HOLD + retract;
  const drawn = (ms: number) => length * easeInOut(clamp(ms / arrives, 0, 1));
  const gone = (ms: number) => length * easeIn(clamp((ms - arrives - HOLD) / retract, 0, 1));
  const steps = 64;
  const times = Array.from({ length: steps + 1 }, (_, i) => (i / steps) * total);
  const segments = legs.map((leg) => {
    const angle = round((Math.atan2(leg.dy, leg.dx) * 180) / Math.PI);
    return {
      width: round(leg.length + LINE),
      frames: times.map((ms): Keyframe => {
        const a = clamp(gone(ms) - leg.start, 0, leg.length);
        const b = clamp(drawn(ms) - leg.start, 0, leg.length);
        // Shown from a to b of its length, and half the line's width past each, for the corners.
        const k = b > a ? (b - a + LINE) / (leg.length + LINE) : 0;
        return {
          offset: fine(ms / total),
          opacity: k ? 1 : 0,
          transform: `${at(leg.from)} rotate(${angle}deg) translateX(${round(a - LINE / 2)}px) scaleX(${fine(k)})`,
        };
      }),
    };
  });
  const opacity = fading(from, to);
  const head: Keyframe[] = [];
  for (let i = 0; i <= SAMPLES; i++) {
    // Its easing is in its frames, so the point can fade after it lands in the same animation.
    const u = i / SAMPLES;
    head.push({
      offset: fine((u * arrives) / (arrives + SETTLE)),
      opacity: fine(opacity(u)),
      transform: at(pointAt(drawn(u * arrives))),
    });
  }
  head.push({ offset: 1, opacity: 0, transform: head.at(-1)!.transform });
  return { segments, head, arrives, total, lands: to.shown };
}

/**
 * Where an end of a wire lies in the layer: the point given when its row is on screen in the list,
 * else that point moved to the list's nearer edge, or nothing when its row is not shown at all
 * (its folder folded, another tab, no row).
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
 * Where a wire enters when its sender has no row shown (a workflow's chat, a folded folder): down
 * the rail from just above its reader's row.
 */
export function dropFrom(to: Point): FlightEnd {
  return { x: to.x, y: to.y - 34, shown: false };
}
/** Where a wire leaves when its reader has no row shown: up the rail from its sender's row. */
export function liftTo(from: Point): FlightEnd {
  return { x: from.x, y: from.y - 30, shown: false };
}
