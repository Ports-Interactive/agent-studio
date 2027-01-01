import { describe, expect, it } from 'vitest';
import {
  agoText,
  rowClass,
  rowMarked,
  rowStands,
  standsSince,
  standText,
} from './row-stand';
import { firstWays } from './row-ways';

const at = (minute: number) => new Date(Date.UTC(2026, 11, 29, 3, minute)).toISOString();
const reply = (more = {}) => ({
  role: 'assistant' as const,
  status: 'complete' as const,
  createdAt: at(10),
  ...more,
});
const chat = (messages: object[], more = {}) =>
  ({ id: 'one', updatedAt: at(30), messages, ...more }) as Parameters<typeof standsSince>[0];

describe('how a row stands', () => {
  it('works or waits by itself', () => {
    expect(rowStands({ works: true, listed: true })).toBe('works');
    expect(rowStands({ works: true, waits: true, listed: true })).toBe('waits');
    // What it told its user on the way changes nothing: it goes on.
    expect(rowStands({ works: true, ended: true, listed: true })).toBe('works');
  });

  it("is its user's turn, and then was read", () => {
    expect(rowStands({ asks: true, works: true, waits: true, listed: true })).toBe('asks');
    // A stop cut one off, which goes on once its user says so: its question goes before that.
    expect(rowStands({ cut: true, ended: true, listed: true })).toBe('cut');
    expect(rowStands({ cut: true, asks: true })).toBe('asks');
    expect(rowStands({ ended: true, listed: true })).toBe('done');
    expect(rowStands({ ended: true, failed: true, listed: true })).toBe('bad');
    expect(rowStands({ listed: true })).toBe('read');
  });

  it('is as any other outside the chats in use', () => {
    expect(rowStands({})).toBeUndefined();
    expect(rowClass(undefined, false)).toBeUndefined();
  });

  it('is marked once it ended or asks, and after that where what was read keeps its marks', () => {
    const plain = { ...firstWays, read: [] };
    for (const stand of ['done', 'asks', 'cut', 'bad'] as const)
      expect(rowMarked(stand, undefined, plain), stand).toBe(true);
    for (const stand of ['works', 'waits', undefined] as const)
      expect(rowMarked(stand, 5, firstWays), stand).toBe(false);
    expect(rowMarked('read', 5, firstWays)).toBe(true);
    expect(rowMarked('read', 5, plain)).toBe(false);
    // Of one that was never used nothing is told.
    expect(rowMarked('read', undefined, firstWays)).toBe(false);
    expect(rowClass('read', true)).toEqual(['stands', 'is-read', 'is-new', 'is-dim']);
    expect(rowClass('works', false)).toEqual(['stands', 'is-work', false, false]);
    expect(rowClass('cut', true)).toEqual(rowClass('asks', true));
  });
});

describe('since when it stands so', () => {
  const minute = (iso: string) => Date.parse(iso);

  it('is told in the fewest words', () => {
    const of = (seconds: number) => agoText(seconds * 1000);
    expect([of(-5), of(59), of(60), of(3599)]).toEqual(['now', 'now', '1m ago', '59m ago']);
    expect([of(3600), of(86_399), of(86_400 * 3)]).toEqual(['1h ago', '23h ago', '3d ago']);
    expect(standText('done', '1m ago')).toBe('Finished 1m ago');
    expect(standText('asks', 'now')).toBe('Asked now');
    expect(standText('cut', '1m ago')).toBe('Cut off 1m ago');
    expect(standText('works', '1m ago')).toBeUndefined();
    expect(standText('done', undefined)).toBeUndefined();
  });

  it('is when its last reply ended, whatever the app compacted since', () => {
    const compacted = reply({ createdAt: at(50), durationMs: 1000, idleCompact: true });
    const ended = chat([reply({ durationMs: 120_000 }), compacted]);
    expect(standsSince(ended)).toBe(minute(at(12)));
    // One its user stopped: its chat was changed last then, but never before the reply began.
    expect(standsSince(chat([reply({ status: 'cancelled' })]))).toBe(minute(at(30)));
    expect(standsSince(chat([reply()], { updatedAt: at(5) }))).toBe(minute(at(10)));
    expect(standsSince(chat([]))).toBeUndefined();
  });

  it('is when the reply ended that its user hears of, whatever it answered an agent since', () => {
    const user = { role: 'user', status: 'complete', createdAt: at(1) };
    const asked = { ...user, createdAt: at(20), answerTo: 'its-chat' };
    const answer = reply({ createdAt: at(21), durationMs: 1000 });
    const own = [user, reply({ durationMs: 120_000 }), asked, answer];
    expect(standsSince(chat(own))).toBe(minute(at(12)));
    // Of one that nobody noted the end of, the chat's last change tells nothing any more.
    expect(standsSince(chat([user, reply(), asked, answer]))).toBeUndefined();
    // One that a stop cut off waits since then, and one that only agents asked stands as they left it.
    const cut = reply({ createdAt: at(21), status: 'cancelled', cutOff: { at: at(22), by: 'app' } });
    expect(standsSince(chat([...own.slice(0, 3), cut]))).toBe(minute(at(22)));
    expect(standsSince(chat([asked, answer]))).toBe(minute(at(21)) + 1000);
  });

  it('is when a stop cut it off, or when it had asked something by then', () => {
    const cutOff = { at: at(20), by: 'computer' };
    const cut = (more = {}) => reply({ status: 'cancelled', durationMs: 5, cutOff, ...more });
    expect(standsSince(chat([cut()]))).toBe(minute(at(20)));
    const asked = { status: 'pending', askedAt: at(15) };
    expect(standsSince(chat([cut({ questions: [asked] })]))).toBe(minute(at(15)));
    expect(standsSince(chat([cut({ questions: [{ status: 'pending' }] })]))).toBeUndefined();
    // The agent that goes on shows a plan again, which nobody answers until then.
    const plan = { ...asked, planApproval: { action: 'exit', text: 'A plan' } };
    expect(standsSince(chat([cut({ questions: [plan] })]))).toBe(minute(at(20)));
    expect(standsSince(chat([cut({ questions: [{ status: 'answered' }] })]))).toBe(minute(at(20)));
    expect(standsSince(chat([cut({ cutOff: { at: 'later', by: 'app' } })]))).toBeUndefined();
  });

  it('is when its computer noted that it asked', () => {
    const asks = (questions: object[], elicitations: object[] = []) =>
      standsSince(chat([reply({ status: 'running', questions, elicitations })]));
    const pending = (minutes: number) => ({ status: 'pending', askedAt: at(minutes) });
    expect(asks([pending(20)])).toBe(minute(at(20)));
    // The first of those that still wait, whichever was answered before.
    const answered = { ...pending(11), status: 'answered' };
    expect(asks([answered, pending(25), pending(22)])).toBe(minute(at(22)));
    expect(asks([answered], [pending(24)])).toBe(minute(at(24)));
    // An earlier release noted nothing, and its question has no age that is made up.
    expect(asks([{ status: 'pending' }])).toBeUndefined();
    expect(asks([pending(20), { status: 'pending' }])).toBeUndefined();
  });
});
