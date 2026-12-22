import { describe, expect, it } from 'vitest';
import type { Message } from './domain';
import type { PcMessage } from './pc-reservations';
import {
  arrivingMail,
  compactingNow,
  dropFrom,
  flightEnd,
  freshMessages,
  FRESH_MS,
  liftTo,
  RAIL_GAP,
  SETTLE,
  unreadByChat,
  unreadNote,
  wireFlight,
  wireRail,
  type WirePiece,
} from './sidebar-motion';

const reply = (status: Message['status'], compactions?: Message['compactions']) =>
  ({
    id: 'r1',
    role: 'assistant',
    text: '',
    blocks: [],
    createdAt: '2026-12-06T10:00:00.000Z',
    status,
    compactions,
  }) as Message;
const mail = (id: number, from: string, to: string, sentAt: number): PcMessage => ({
  id,
  from,
  to,
  sentAt,
});
// Where a keyframe puts its element's top left corner.
const place = (frame: Keyframe) => {
  const [, x, y] = /translate\((-?[\d.]+)px, (-?[\d.]+)px\)/.exec(String(frame.transform))!;
  return { x: Number(x), y: Number(y) };
};
// How much of what a piece's window holds shows at a share of its flight, between its frames,
// which place the window from the layer's origin.
const showing = (piece: WirePiece, offset: number) => {
  const { frames } = piece;
  const i = frames.findIndex((f) => Number(f.offset) >= offset);
  const [a, b] = [frames[Math.max(0, i - 1)], frames[i]];
  const span = Number(b.offset) - Number(a.offset);
  const k = span > 0 ? (offset - Number(a.offset)) / span : 1;
  const [from, to] = [place(a), place(b)];
  const x = from.x + (to.x - from.x) * k - piece.x;
  const y = from.y + (to.y - from.y) * k - piece.y;
  const shown = Math.max(0, piece.width - Math.abs(x)) * Math.max(0, piece.height - Math.abs(y));
  return shown / (piece.width * piece.height);
};

describe('sidebar motion', () => {
  it('marks a chat compacting only while its running reply compacts', () => {
    const running = { id: 'c1', revision: 1, status: 'running', trigger: 'auto' } as const;
    expect(compactingNow(reply('running', [running]))).toBe(true);
    expect(compactingNow(reply('running', [{ ...running, revision: 2, status: 'complete' }]))).toBe(
      false,
    );
    // A reply that ended before its compaction was confirmed no longer compacts.
    expect(compactingNow(reply('cancelled', [running]))).toBe(false);
    expect(compactingNow(reply('running'))).toBe(false);
    expect(compactingNow(undefined)).toBe(false);
    // A /compact reply compacts from its start, before the CLI says so, until it is confirmed.
    const compact = (compactions?: Parameters<typeof reply>[1]) => ({
      ...reply('running', compactions),
      compact: true,
    });
    expect(compactingNow(compact())).toBe(true);
    expect(compactingNow(compact([running]))).toBe(true);
    expect(compactingNow(compact([{ ...running, revision: 2, status: 'complete' }]))).toBe(false);
    expect(compactingNow({ ...compact(), status: 'complete' })).toBe(false);
  });

  it('groups the messages chats have not read by reader, and names who sent them', () => {
    const messages = [mail(1, 'bench', 'ui', 0), mail(2, 'art', 'ui', 0), mail(3, 'ui', 'art', 0)];
    const byChat = unreadByChat(messages);
    expect(byChat.get('ui')?.map((m) => m.id)).toEqual([1, 2]);
    expect(byChat.get('art')?.map((m) => m.id)).toEqual([3]);
    expect(byChat.has('bench')).toBe(false);
    const titles = (id: string) => ({ bench: 'Chunk benchmark', art: 'Level art' })[id] ?? id;
    expect(unreadNote([mail(4, 'bench', 'art', 0)], titles)).toBe('Message from Chunk benchmark');
    expect(unreadNote(byChat.get('ui')!, titles)).toBe('2 messages from other chats');
    expect(unreadNote([], titles)).toBeUndefined();
  });

  it('flies only messages a window has not seen, while they are fresh', () => {
    const now = 1_000_000;
    const messages = [
      mail(1, 'a', 'b', now - 500),
      mail(2, 'a', 'b', now - FRESH_MS - 1),
      mail(3, 'b', 'a', now - 100),
    ];
    expect(freshMessages(messages, new Set([3]), now).map((m) => m.id)).toEqual([1]);
  });

  it('hides an envelope only while every message it holds still travels', () => {
    const now = 1_000_000;
    const flying = mail(1, 'bench', 'ui', now - 200);
    expect([...arrivingMail([flying], new Set(), now)]).toEqual(['ui']);
    // Landed, or sent before the window heard of it, it shows.
    expect(arrivingMail([flying], new Set([1]), now).size).toBe(0);
    expect(arrivingMail([mail(2, 'bench', 'ui', now - FRESH_MS)], new Set(), now).size).toBe(0);
    // A second message to a chat whose envelope shows keeps it shown while it travels.
    const landed = mail(3, 'art', 'ui', now - 2000);
    expect(arrivingMail([landed, flying], new Set([3]), now).size).toBe(0);
  });

  it('places an end of a flight on screen, at the list edge past it, or nowhere', () => {
    const list = { top: 100, bottom: 400 };
    const point = { x: 200, y: 250 };
    expect(flightEnd(point, { top: 240, bottom: 260 }, list)).toEqual({ ...point, shown: true });
    expect(flightEnd({ x: 200, y: 50 }, { top: 40, bottom: 60 }, list)).toEqual({
      x: 200,
      y: 100,
      shown: false,
    });
    expect(flightEnd({ x: 200, y: 450 }, { top: 440, bottom: 460 }, list)).toEqual({
      x: 200,
      y: 400,
      shown: false,
    });
    expect(flightEnd(undefined, { top: 240, bottom: 260 }, list)).toBeUndefined();
    expect(flightEnd(point, undefined, list)).toBeUndefined();
  });

  it('draws one stroke with rounded corners out to its rail, along it and into its reader', () => {
    const from = { x: 49, y: 300, shown: true };
    const to = { x: 49, y: 120, shown: true };
    const wire = wireFlight(from, to, 37)!;
    expect(wire.lands).toBe(true);
    // Out of its sender's row, round a corner, up the rail, round another and into its reader.
    expect(wire.path).toBe('M 49 300 H 41 A 4 4 0 0 1 37 296 V 124 A 4 4 0 0 1 41 120 H 49');
    expect(wire.line).toBe(1.5);
    // Its windows tile it: round the first corner, the rail, the second. Each reaches a pixel
    // past its ends and into the next, so that a browser rounding their sizes leaves no gap.
    const [first, rail, last] = wire.pieces;
    expect(wire.pieces.map(({ x, y, width, height }) => ({ x, y, width, height }))).toEqual([
      { x: 35.25, y: 295, width: 14.75, height: 6.75 },
      { x: 35.25, y: 123, width: 3.5, height: 174 },
      { x: 35.25, y: 118.25, width: 14.75, height: 6.75 },
    ]);
    expect(rail.y + rail.height - first.y).toBe(2);
    expect(last.y + last.height - rail.y).toBe(2);

    const arrived = wire.arrives / wire.total;
    for (const piece of wire.pieces) {
      // What a window holds stays in place while it slides.
      expect(piece.back.map((f) => f.offset)).toEqual(piece.frames.map((f) => f.offset));
      for (const [i, frame] of piece.frames.entries()) {
        const slid = place(frame);
        const held = place(piece.back[i]);
        expect(Math.abs(slid.x - piece.x + held.x)).toBeLessThan(1e-6);
        expect(Math.abs(slid.y - piece.y + held.y)).toBeLessThan(1e-6);
      }
      // None of it shows at first, all of it once the point plugs in, and none at the end.
      expect(showing(piece, 0)).toBe(0);
      expect(showing(piece, arrived)).toBeCloseTo(1, 3);
      expect(showing(piece, 1)).toBe(0);
    }
    // A window opens only once the one before it has, and closes only once it has closed: one
    // stroke drawn by its point and run in from its tail.
    const offsets = new Set(wire.pieces.flatMap((p) => p.frames.map((f) => Number(f.offset))));
    for (const offset of offsets) {
      const shares = wire.pieces.map((piece) => showing(piece, offset));
      for (let i = 1; i < shares.length; i++) {
        if (offset <= arrived && shares[i] > 0) expect(shares[i - 1]).toBeCloseTo(1, 3);
        if (offset > arrived && shares[i] < 1) expect(shares[i - 1]).toBeCloseTo(0, 3);
      }
    }

    // Its point leads it from one end to the other, round the corners, and fades once in.
    const travel = wire.head.slice(0, -1);
    expect(place(travel[0])).toEqual({ x: 49, y: 300 });
    expect(place(travel.at(-1)!)).toEqual({ x: 49, y: 120 });
    const corner = (p: { x: number; y: number }, cy: number) =>
      p.x <= 41.01 && Math.abs(Math.hypot(p.x - 41, p.y - cy) - 4) < 0.01;
    const onTheWire = (p: { x: number; y: number }) =>
      (Math.abs(p.y - 300) < 0.01 && p.x >= 40.99) ||
      (p.y >= 295.99 && corner(p, 296)) ||
      (Math.abs(p.x - 37) < 0.01 && p.y >= 123.99 && p.y <= 296.01) ||
      (p.y <= 124.01 && corner(p, 124)) ||
      (Math.abs(p.y - 120) < 0.01 && p.x >= 40.99);
    const points = travel.map(place);
    for (const point of points) expect(onTheWire(point)).toBe(true);
    expect(points.some((p) => p.x > 37.1 && p.x < 40.9 && p.y > 296)).toBe(true);
    expect(points.some((p) => p.x > 37.1 && p.x < 40.9 && p.y < 124)).toBe(true);
    expect(travel[0].opacity).toBe(0);
    expect(travel.at(-1)!.opacity).toBe(1);
    expect(travel.at(-1)!.offset).toBeCloseTo(wire.arrives / (wire.arrives + SETTLE), 3);
    expect(wire.head.at(-1)).toMatchObject({ offset: 1, opacity: 0 });

    // Longer wires take longer, within bounds; it holds, then runs in.
    const length = 16 + 4 * Math.PI + 172;
    expect(wire.arrives).toBe(Math.round(260 + length * 0.9));
    expect(wire.total).toBe(wire.arrives + 240 + Math.round(200 + length * 0.4));
    expect(wireFlight(from, { ...to, y: 270 }, 37)!.arrives).toBe(340);

    // Off screen, an end is where the rail meets the list's edge, with no corner of its own.
    const entering = wireFlight({ x: 49, y: 40, shown: false }, to, 37)!;
    expect(entering.path).toBe('M 37 40 V 116 A 4 4 0 0 0 41 120 H 49');
    expect(entering.pieces).toHaveLength(2);
    expect(place(entering.head[0])).toEqual({ x: 37, y: 40 });
    expect(entering.head[0].opacity).toBe(0);
    const leaving = wireFlight(from, { x: 49, y: 40, shown: false }, 37)!;
    expect(leaving.path).toBe('M 49 300 H 41 A 4 4 0 0 1 37 296 V 40');
    expect(leaving.lands).toBe(false);
    expect(leaving.head.at(-2)!.opacity).toBe(0);
    expect(wireFlight({ ...from, shown: false }, { ...to, shown: false }, 37)).toBeUndefined();
    expect(wireFlight(from, { ...to, y: 300.5 }, 37)).toBeUndefined();
  });

  it("keeps the wire's straight parts and its windows on the device's pixels", () => {
    // A display at 150%, with the layer half a CSS pixel down its pixels.
    const grid = { ratio: 1.5, x: 0, y: 37.5 };
    const wire = wireFlight(
      { x: 49.2, y: 300.4, shown: true },
      { x: 49.1, y: 120.3, shown: true },
      37.1,
      grid,
    )!;
    // Two of its pixels thick, the nearest to 1.5 CSS pixels.
    expect(wire.line).toBeCloseTo(4 / 3, 6);
    const pixel = (v: number, origin: number) => {
      const device = (origin + v) * grid.ratio;
      expect(Math.abs(device - Math.round(device))).toBeLessThan(0.002);
    };
    const [sx, sy, , , , , , , x, , , , , , , , , ey, ex] = wire.path
      .match(/-?[\d.]+/g)!
      .map(Number);
    // Its ends, and the edges of its rail and of the lines into its rows, fall between pixels,
    // within a pixel of where they were asked for.
    for (const [v, asked] of [
      [sx, 49.2],
      [ex, 49.1],
    ]) {
      pixel(v, grid.x);
      expect(Math.abs(v - asked)).toBeLessThan(1 / grid.ratio);
    }
    for (const side of [-1, 1]) {
      pixel(x + (side * wire.line) / 2, grid.x);
      pixel(sy + (side * wire.line) / 2, grid.y);
      pixel(ey + (side * wire.line) / 2, grid.y);
    }
    expect(Math.abs(x - 37.1)).toBeLessThan(1 / grid.ratio);
    // Its windows' edges too, so that they meet on a pixel's edge.
    for (const piece of wire.pieces) {
      pixel(piece.x, grid.x);
      pixel(piece.x + piece.width, grid.x);
      pixel(piece.y, grid.y);
      pixel(piece.y + piece.height, grid.y);
    }
  });

  it('runs the rail in the gap left of the rows it joins, never past the edge', () => {
    // Clear of the bar the open chat's row starts with, at the rows' left edge.
    expect(wireRail([43, 43])).toBe(43 - RAIL_GAP);
    expect(RAIL_GAP).toBeGreaterThan(4);
    // Left of both when they differ, as a pinned row and a row in a folder do.
    expect(wireRail([43, 10])).toBe(10 - RAIL_GAP);
    expect(wireRail([5])).toBe(2);
    expect(wireRail([])).toBe(2);
  });

  it('drops in or lifts off along the rail where a row has none', () => {
    // Without a row for its sender it comes down from just above its reader's row, and without one
    // for its reader it goes up from its sender's.
    expect(dropFrom({ x: 49, y: 120 })).toEqual({ x: 49, y: 86, shown: false });
    expect(liftTo({ x: 49, y: 300 })).toEqual({ x: 49, y: 270, shown: false });
  });
});
