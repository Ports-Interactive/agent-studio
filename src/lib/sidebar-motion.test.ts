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
  messageFlight,
  unreadByChat,
  unreadNote,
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
    expect(
      compactingNow(reply('running', [{ ...running, revision: 2, status: 'complete' }])),
    ).toBe(false);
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

  it('flies from its sender to its reader over the titles, and lands upright at full size', () => {
    const from = { x: 230, y: 300, shown: true };
    const to = { x: 236, y: 120, shown: true };
    const flight = messageFlight(from, to, 10)!;
    expect(flight.lands).toBe(true);
    expect(flight.to).toEqual({ x: 236, y: 120 });
    const first = flight.frames[0];
    const last = flight.frames.at(-1)!;
    // Centred on each end: the envelope is 14px.
    expect(place(first)).toEqual({ x: 223, y: 293 });
    expect(place(last)).toEqual({ x: 229, y: 113 });
    expect(first.opacity).toBe(0);
    expect(last.opacity).toBe(1);
    expect(String(last.transform)).toContain('rotate(0deg) scale(1)');
    // It bends left of both ends, never past the left edge given.
    const xs = flight.frames.map((f) => place(f).x + 7);
    expect(Math.min(...xs)).toBeLessThan(220);
    expect(Math.min(...xs)).toBeGreaterThanOrEqual(10);
    expect(flight.arc).toMatch(/^M 230 300 Q [\d.]+ 210 236 120$/);
    // Its dots trail it on the same path and are gone as it lands.
    expect(flight.trail.map(place)).toEqual(flight.frames.map(place));
    expect(flight.trail.at(-1)!.opacity).toBe(0);
    // Longer flights take longer, within bounds.
    expect(flight.duration).toBeGreaterThan(560);
    expect(flight.duration).toBeLessThanOrEqual(1100);
    expect(messageFlight(from, { ...from, y: 330 }, 10)!.duration).toBe(560);
  });

  it('fades in or out where a row is off screen, and drops in or lifts off without one', () => {
    const shown = { x: 230, y: 300, shown: true };
    const edge = { x: 236, y: 40, shown: false };
    const leaving = messageFlight(shown, edge, 10)!;
    expect(leaving.lands).toBe(false);
    expect(leaving.frames.at(-1)!.opacity).toBe(0);
    const entering = messageFlight(edge, shown, 10)!;
    expect(entering.lands).toBe(true);
    // From the edge it fades in more slowly than from a row.
    const early = (f: ReturnType<typeof messageFlight>) => Number(f!.frames[3].opacity);
    expect(early(entering)).toBeLessThan(early(messageFlight(shown, { ...shown, y: 40 }, 10)));
    expect(messageFlight(edge, { ...edge, y: 500 }, 10)).toBeUndefined();
    // Without a row for its sender it drops in above the reader's envelope, and without one for
    // its reader it lifts off its sender's row.
    expect(dropFrom({ x: 236, y: 120 })).toEqual({ x: 226, y: 86, shown: false });
    expect(liftTo({ x: 230, y: 300 })).toEqual({ x: 200, y: 270, shown: false });
  });
});
