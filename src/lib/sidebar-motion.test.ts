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

  it('draws a wire out to its rail, along it and into its reader, then runs it in', () => {
    const from = { x: 13, y: 300, shown: true };
    const to = { x: 13, y: 120, shown: true };
    const wire = wireFlight(from, to, 4)!;
    expect(wire.lands).toBe(true);
    // Three straight parts: out to the rail, up it, and in.
    expect(wire.segments.map((s) => s.width)).toEqual([10.5, 181.5, 10.5]);
    const leg = (n: number, k: number) => String(wire.segments[n].frames[k].transform);
    expect(leg(0, 0)).toMatch(/^translate\(13px, 300px\) rotate\(180deg\)/);
    expect(leg(1, 0)).toMatch(/^translate\(4px, 300px\) rotate\(-90deg\)/);
    expect(leg(2, 0)).toMatch(/^translate\(4px, 120px\) rotate\(0deg\)/);
    // Nothing is drawn at first; by the time it arrives all of it is, and at its end none.
    const drawn = (k: number) =>
      wire.segments.map((s) =>
        Number(/scaleX\(([\d.]+)\)/.exec(String(s.frames[k].transform))![1]),
      );
    expect(drawn(0)).toEqual([0, 0, 0]);
    const arrived = Math.ceil((wire.arrives / wire.total) * 64);
    expect(drawn(arrived)).toEqual([1, 1, 1]);
    expect(drawn(64)).toEqual([0, 0, 0]);
    // Its point leads it from one end to the other and fades once in.
    const travel = wire.head.slice(0, -1);
    expect(place(travel[0])).toEqual({ x: 13, y: 300 });
    expect(place(travel.at(-1)!)).toEqual({ x: 13, y: 120 });
    expect(travel[0].opacity).toBe(0);
    expect(travel.at(-1)!.opacity).toBe(1);
    expect(travel.at(-1)!.offset).toBeCloseTo(wire.arrives / (wire.arrives + SETTLE), 3);
    expect(wire.head.at(-1)).toMatchObject({ offset: 1, opacity: 0 });
    // Longer wires take longer, within bounds; it holds, then runs in.
    expect(wire.arrives).toBe(Math.round(260 + 198 * 0.9));
    expect(wire.total).toBe(wire.arrives + 240 + Math.round(200 + 198 * 0.4));
    expect(wireFlight(from, { ...to, y: 270 }, 4)!.arrives).toBe(340);
    // Off screen, an end is where the rail meets the list's edge, without a part of its own.
    const entering = wireFlight({ x: 13, y: 40, shown: false }, to, 4)!;
    expect(entering.segments).toHaveLength(2);
    expect(place(entering.head[0])).toEqual({ x: 4, y: 40 });
    expect(entering.head[0].opacity).toBe(0);
    const leaving = wireFlight(from, { x: 13, y: 40, shown: false }, 4)!;
    expect(leaving.lands).toBe(false);
    expect(leaving.head.at(-2)!.opacity).toBe(0);
    expect(wireFlight({ ...from, shown: false }, { ...to, shown: false }, 4)).toBeUndefined();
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
