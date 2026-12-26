import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  followOutput,
  grown,
  hasLines,
  noText,
  wholeText,
  type LivePart,
  type LiveText,
} from './live-output';

const part = (lines: string, line: string, from: number, more: Partial<LivePart> = {}) => ({
  lines,
  line,
  from,
  seen: from + line.length,
  known: true,
  over: false,
  ...more,
});

describe('what a command printed so far', () => {
  it('takes the line it is at anew until that ends', () => {
    const first = grown(noText, part('one\n', '10%', 4));
    expect([first.pieces, first.line]).toEqual([['one'], '10%']);
    const again = grown(first, part('', '90%', 4));
    expect(wholeText(again)).toBe('one\n90%');
    const ended = grown(again, part('100%\n\nend\n', '', 14));
    expect(wholeText(ended)).toBe('one\n100%\n\nend');
    expect(ended.at).toEqual({ from: 14, seen: 14, known: true });
  });

  it('is kept in pieces of which only the last grows', () => {
    const lines = (count: number) => 'a line of some length\n'.repeat(count);
    let text = grown(noText, part(lines(600), '', 1));
    const [first] = text.pieces;
    text = grown(text, part(lines(400), '', 2));
    text = grown(text, part(lines(1), '', 3));
    expect(text.pieces).toHaveLength(2);
    expect(text.pieces[0]).toBe(first);
    expect(wholeText(text).split('\n')).toHaveLength(1001);
    expect(hasLines(noText)).toBe(false);
    expect(hasLines(text)).toBe(true);
  });
});

describe('following a command', () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  /** Answers each ask in turn, and the last one for good. */
  function computer(answers: (LivePart | Error)[]) {
    const asks: unknown[] = [];
    const read = async (after?: unknown) => {
      asks.push(after);
      const answer = answers[Math.min(asks.length, answers.length) - 1];
      if (answer instanceof Error) throw answer;
      return answer;
    };
    const told: LiveText[] = [];
    const tells = (text: LiveText) => void told.push(text);
    return { asks, read, told, tells };
  }

  it('asks from where it is until the command is over', async () => {
    const host = computer([
      part('one\n', 'tw', 4),
      part('two\n', '', 8),
      part('three\n', '', 14, { over: true }),
    ]);
    followOutput({ ...host, waits: true, rest: 80 });
    await vi.advanceTimersByTimeAsync(1000);
    expect(host.asks).toEqual([
      undefined,
      { from: 4, seen: 6, known: true },
      { from: 8, seen: 8, known: true },
    ]);
    expect(host.told.map(wholeText)).toEqual(['one\ntw', 'one\ntwo', 'one\ntwo\nthree']);
  });

  it('stops as its reader closes it, and goes on from there as they open it again', async () => {
    const host = computer([part('one\n', '', 4)]);
    const stop = followOutput({ ...host, waits: true, rest: 80 });
    await vi.advanceTimersByTimeAsync(40);
    stop();
    await vi.advanceTimersByTimeAsync(1000);
    expect(host.asks).toHaveLength(1);
    const text = host.told.at(-1);
    followOutput({ ...host, text, waits: true, rest: 80 })();
    followOutput({ ...host, text, waits: true, rest: 80 });
    await vi.advanceTimersByTimeAsync(0);
    expect(host.asks.slice(1)).toEqual([{ from: 4, seen: 4, known: true }]);
  });

  it('waits for a command nobody knows yet, but not for one beside its reply', async () => {
    const unknown = part('', '', 0, { known: false });
    const foreground = computer([unknown, part('one\n', '', 4, { over: true })]);
    followOutput({ ...foreground, waits: true, rest: 80 });
    const beside = computer([unknown]);
    followOutput({ ...beside, waits: false, rest: 80 });
    await vi.advanceTimersByTimeAsync(1000);
    expect(foreground.told.map((text) => text.at?.known)).toEqual([false, true]);
    expect(beside.asks).toHaveLength(1);
  });

  it('is asked once of a computer that cannot say', async () => {
    const host = computer([new Error('Unknown request.')]);
    followOutput({ ...host, waits: true, rest: 80 });
    await vi.advanceTimersByTimeAsync(1000);
    expect(host.asks).toHaveLength(1);
    expect(host.told).toEqual([{ ...noText, at: { from: 0, seen: 0, known: false } }]);
  });
});
