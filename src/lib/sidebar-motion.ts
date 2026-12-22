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

/**
 * Whether any of it moves. Sidebar animations in Settings → Appearance turns it off (requested
 * 2026-12-07: "add a option on the settings to disable the icon animations (+ the agent message
 * (the one between agents) animation)") by taking this class off the root element, which the
 * marks' own styles need to animate, and so does a system that asks for less motion.
 */
export const sidebarMoves = () =>
  document.documentElement.classList.contains('sidebar-motion') &&
  matchMedia('(prefers-reduced-motion: no-preference)').matches;

/**
 * A running reply compacts its context now, as its own live row says (`compactionLabel`): one
 * whose compaction runs, or a /compact reply from its start until its compaction completed.
 */
export function compactingNow(reply: Message | undefined): boolean {
  return (
    reply?.status === 'running' &&
    (reply.compact
      ? !reply.compactions?.some((c) => c.status === 'complete')
      : !!reply.compactions?.some((c) => c.status === 'running'))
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
  if (!sidebarMoves()) return { duration: 0 };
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
 * The device's pixels under the layer, which the wire keeps its straight parts and its windows on
 * so that it shows sharp and whole: how many there are to a CSS pixel, and where the layer's top
 * left corner lies in the window.
 */
export interface PixelGrid extends Point {
  ratio: number;
}

/**
 * A part of the wire behind a window of its own. The windows tile the wire, each showing all of
 * the wire that lies within it, so that together they show one stroke; each slides along the
 * wire's way to show it drawn up to its point, and later from its tail on.
 */
export interface WirePiece {
  /**
   * Its window, in the layer's coordinates. The window and what it holds sit at the layer's
   * origin and their frames move them there: an SVG laid out at a fraction of a CSS pixel is drawn
   * up to a device pixel off the place its view box gives, which a transform keeps exact.
   */
  x: number;
  y: number;
  width: number;
  height: number;
  /** The window's frames, which slide it open as the point draws its part and shut behind the tail. */
  frames: Keyframe[];
  /** Its content's: the opposite move, which holds the wire in place while its window slides. */
  back: Keyframe[];
}

/**
 * How a message travels: a wire drawn from its sender's row along a rail left of the rows and into
 * its reader's, led by a point; once in, it holds a moment and then runs into its reader. The user
 * chose it on 2026-12-06 from three ways shown side by side, after the envelope that first flew
 * between rows felt "a little childish", and asked for one smooth line rather than straight parts
 * that met at notched corners: it is one stroke with rounded corners (`path`), which moves by
 * transforms alone as its windows slide open (`pieces`).
 */
export interface Flight {
  /** The whole wire, in the layer's coordinates. */
  path: string;
  /** How thick it is: whole device pixels, so its straight parts show sharp. */
  line: number;
  pieces: WirePiece[];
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
const fine = (value: number) => Math.round(value * 1000) / 1000;
const precise = (value: number) => Math.round(value * 100000) / 100000;
const easeInOut = (t: number) => (t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2);
const easeIn = (t: number) => t ** 2;
const at = ({ x, y }: Point) => `translate(${fine(x)}px, ${fine(y)}px)`;

/** How long the leading point takes to fade once it plugs in. */
export const SETTLE = 180;
/** How thick the line is, before it takes whole device pixels. */
const LINE = 1.5;
/** How round its corners are. */
const CORNER = 4;
/** How long it holds once in, before it runs into its reader. */
const HOLD = 240;
/** How often its frames sample its way: a frame of the 240 Hz displays it is drawn on. */
const FRAME_MS = 4;
/**
 * How far its windows reach past its ends and into each other where they meet, which a browser
 * rounding their sizes to its pixels then never cuts short or parts.
 */
const OVERLAP = 1;
/**
 * How far left of the rows it joins its rail runs, clear of the bar that marks the open chat's
 * row (requested 2026-12-06: a rail down the rows' own edge "overlaps with the selected effect").
 */
export const RAIL_GAP = 6;

/** Where the rail runs for rows whose left edges are given, never past `edge`. */
export function wireRail(lefts: readonly number[], edge = 2): number {
  return lefts.length ? Math.max(edge, Math.min(...lefts) - RAIL_GAP) : edge;
}

/** It fades in as it leaves a row shown, more slowly from the list's edge, and out at the edge. */
function fading(from: { shown: boolean }, to: { shown: boolean }) {
  const rise = from.shown ? 0.1 : 0.3;
  return (t: number) => Math.min(clamp(t / rise, 0, 1), to.shown ? 1 : clamp((1 - t) / 0.3, 0, 1));
}

/** A stretch of the wire's way: how long it is, and where along it a distance falls. */
interface Stretch {
  length: number;
  at: (along: number) => Point;
}
const straight = (a: Point, b: Point): Stretch => {
  const length = Math.hypot(b.x - a.x, b.y - a.y);
  return {
    length,
    at: (along) => {
      const k = length ? along / length : 0;
      return { x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k };
    },
  };
};
/** A quarter turn round `centre`, from the angle `from` by `turn`. */
const bend = (centre: Point, radius: number, from: number, turn: number): Stretch => {
  const length = Math.abs(turn) * radius;
  return {
    length,
    at: (along) => {
      const angle = from + turn * (length ? along / length : 0);
      return { x: centre.x + radius * Math.cos(angle), y: centre.y + radius * Math.sin(angle) };
    },
  };
};

/**
 * Frames that put an element at `origin` slid along `axis` by `slide` times `sign`, leaving
 * out those a run repeats.
 */
function slides(
  times: readonly number[],
  slide: readonly number[],
  total: number,
  axis: 'x' | 'y',
  sign: number,
  origin: Point = { x: 0, y: 0 },
): Keyframe[] {
  const values = slide.map((v) => fine(v * sign) || 0);
  const frames: Keyframe[] = [];
  for (const [i, ms] of times.entries()) {
    const value = values[i];
    if (i > 0 && i < times.length - 1 && value === values[i - 1] && value === values[i + 1])
      continue;
    frames.push({
      offset: precise(ms / total),
      transform: at({
        x: origin.x + (axis === 'x' ? value : 0),
        y: origin.y + (axis === 'y' ? value : 0),
      }),
    });
  }
  return frames;
}

/** Every `FRAME_MS` from `start`, and `end`. */
function steps(start: number, end: number) {
  const list: number[] = [];
  for (let ms = start; ms < end; ms += FRAME_MS) list.push(ms);
  list.push(end);
  return list;
}

/**
 * The wire from its sender's end into its reader's: out to the rail at `rail`, round a corner,
 * along it and round another into its reader, drawn by a leading point that eases off as it plugs
 * in; once in, it holds and then runs into its reader. An end off screen is where the rail meets
 * the list's edge. Given the device's pixels, its straight parts and windows fall on them.
 */
export function wireFlight(
  from: FlightEnd,
  to: FlightEnd,
  rail: number,
  grid?: PixelGrid,
): Flight | undefined {
  if (!from.shown && !to.shown) return undefined;
  const ratio = grid?.ratio ?? 0;
  const dots = ratio ? Math.max(1, Math.round(LINE * ratio)) : 0;
  const line = ratio ? dots / ratio : LINE;
  // A window reaches past the stroke by a pixel all round.
  const pad = line / 2 + 1;
  // On the device's pixels: a place between two of them, and the middle of a straight stroke
  // whose edges fall between them.
  const pixels = (origin: number) => ({
    edge: (v: number) => (ratio ? Math.round((origin + v) * ratio) / ratio - origin : v),
    middle: (v: number) =>
      ratio ? (Math.round((origin + v) * ratio - dots / 2) + dots / 2) / ratio - origin : v,
  });
  const px = pixels(grid?.x ?? 0);
  const py = pixels(grid?.y ?? 0);
  const x = px.middle(rail);
  const sx = px.edge(from.x);
  const ex = px.edge(to.x);
  const sy = from.shown ? py.middle(from.y) : py.edge(from.y);
  const ey = to.shown ? py.middle(to.y) : py.edge(to.y);
  const rise = ey - sy;
  if (Math.abs(rise) < 1) return undefined;
  const dir = Math.sign(rise);
  const corner = (end: number) => Math.max(0, Math.min(CORNER, end - x, Math.abs(rise) / 2));
  const r1 = from.shown ? corner(sx) : 0;
  const r2 = to.shown ? corner(ex) : 0;
  // Where the rail begins and ends, round its corners.
  const top = sy + dir * r1;
  const bottom = ey - dir * r2;
  const n = (v: number) => String(fine(v));
  const sweep = dir > 0 ? 0 : 1;
  let path = from.shown
    ? `M ${n(sx)} ${n(sy)} H ${n(x + r1)}` +
      (r1 ? ` A ${n(r1)} ${n(r1)} 0 0 ${sweep} ${n(x)} ${n(top)}` : '')
    : `M ${n(x)} ${n(sy)}`;
  path += ` V ${n(bottom)}`;
  if (to.shown)
    path += (r2 ? ` A ${n(r2)} ${n(r2)} 0 0 ${sweep} ${n(x + r2)} ${n(ey)}` : '') + ` H ${n(ex)}`;

  // Its windows: out of its sender's row and round the first corner, revealed from the right;
  // down or up the rail; round the second corner and into its reader's row, from the left.
  // They meet where the rail leaves its corners, each reaching a little into the next.
  let upper = from.shown ? py.edge(sy + dir * Math.max(r1, pad)) : sy;
  let lower = to.shown ? py.edge(ey - dir * Math.max(r2, pad)) : ey;
  if (dir * (lower - upper) < 0) upper = lower = py.edge((upper + lower) / 2);
  const span = (a: number, b: number) => [Math.min(a, b), Math.max(a, b)] as const;
  const pieces: {
    stretches: Stretch[];
    axis: 'x' | 'y';
    sign: number;
    box: { left: number; right: number; top: number; bottom: number };
  }[] = [];
  const left = px.edge(x - pad);
  if (from.shown) {
    const [boxTop, boxBottom] = span(py.edge(sy - dir * pad), py.edge(upper + dir * OVERLAP));
    pieces.push({
      stretches: [
        straight({ x: sx, y: sy }, { x: x + r1, y: sy }),
        ...(r1
          ? [bend({ x: x + r1, y: top }, r1, (-dir * Math.PI) / 2, (-dir * Math.PI) / 2)]
          : []),
      ],
      axis: 'x',
      sign: -1,
      box: { left, right: Math.max(left, px.edge(sx + OVERLAP)), top: boxTop, bottom: boxBottom },
    });
  }
  if (dir * (lower - upper) > 0) {
    const [boxTop, boxBottom] = span(
      py.edge(upper - dir * OVERLAP),
      py.edge(lower + dir * OVERLAP),
    );
    pieces.push({
      stretches: [straight({ x, y: from.shown ? top : sy }, { x, y: to.shown ? bottom : ey })],
      axis: 'y',
      sign: dir,
      box: { left, right: px.edge(x + pad), top: boxTop, bottom: boxBottom },
    });
  }
  if (to.shown) {
    const [boxTop, boxBottom] = span(py.edge(lower - dir * OVERLAP), py.edge(ey + dir * pad));
    pieces.push({
      stretches: [
        ...(r2 ? [bend({ x: x + r2, y: bottom }, r2, Math.PI, (-dir * Math.PI) / 2)] : []),
        straight({ x: x + r2, y: ey }, { x: ex, y: ey }),
      ],
      axis: 'x',
      sign: 1,
      box: { left, right: Math.max(left, px.edge(ex + OVERLAP)), top: boxTop, bottom: boxBottom },
    });
  }
  const stretches = pieces.flatMap((p) => p.stretches);
  const length = stretches.reduce((sum, s) => sum + s.length, 0);
  if (length < 1) return undefined;
  const pointAt = (s: number): Point => {
    let along = clamp(s, 0, length);
    for (const stretch of stretches) {
      if (along <= stretch.length) return stretch.at(along);
      along -= stretch.length;
    }
    const last = stretches.at(-1)!;
    return last.at(last.length);
  };

  const arrives = Math.round(clamp(260 + length * 0.9, 340, 820));
  const retract = Math.round(clamp(200 + length * 0.4, 240, 480));
  const total = arrives + HOLD + retract;
  const drawn = (ms: number) => length * easeInOut(clamp(ms / arrives, 0, 1));
  const gone = (ms: number) => length * easeIn(clamp((ms - arrives - HOLD) / retract, 0, 1));
  // Nothing moves while it holds.
  const times = [...steps(0, arrives), ...steps(arrives + HOLD, total)];
  let start = 0;
  const shown = pieces.map(({ stretches, axis, sign, box }): WirePiece => {
    const first = start;
    const last = (start += stretches.reduce((sum, s) => sum + s.length, 0));
    const low = axis === 'x' ? box.left : box.top;
    const high = axis === 'x' ? box.right : box.bottom;
    const size = high - low;
    // How far along its window, from where the wire comes in, the wire is shown at `s`.
    const reach = (s: number) => {
      const end = sign > 0 ? high : low;
      const place = s <= first ? (sign > 0 ? low : high) : s >= last ? end : pointAt(s)[axis];
      return clamp(sign > 0 ? place - low : high - place, 0, size);
    };
    // The window slides to show its content from the tail to the point: one of the two is
    // always at an end of it, since the tail sets off only once the point has plugged in.
    const slide = times.map((ms) => {
      const shownTo = reach(drawn(ms));
      const goneTo = reach(gone(ms));
      return sign > 0 ? shownTo - size + goneTo : size - shownTo - goneTo;
    });
    return {
      x: box.left,
      y: box.top,
      width: box.right - box.left,
      height: box.bottom - box.top,
      frames: slides(times, slide, total, axis, 1, { x: box.left, y: box.top }),
      back: slides(times, slide, total, axis, -1),
    };
  });
  const opacity = fading(from, to);
  // Its easing is in its frames, so the point can fade after it lands in the same animation.
  const head: Keyframe[] = steps(0, arrives).map((ms) => ({
    offset: precise(ms / (arrives + SETTLE)),
    opacity: fine(opacity(ms / arrives)),
    transform: at(pointAt(drawn(ms))),
  }));
  head.push({ offset: 1, opacity: 0, transform: head.at(-1)!.transform });
  return { path, line, pieces: shown, head, arrives, total, lands: to.shown };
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
