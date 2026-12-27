import { describe, expect, it } from 'vitest';
import { endedSince, lastSeen, sameBlock } from './answer-top';

const message = (id: string, role = 'assistant', status = 'complete') => ({ id, role, status });
const user = (id: string) => message(id, 'user');

describe('the replies that ended since a chat showed last', () => {
  it('are the one that ran and those that came and ended since, in their order', () => {
    const before = [user('u1'), message('a1'), user('u2'), message('a2', 'assistant', 'running')];
    const seen = lastSeen(before);
    expect(seen).toEqual({ id: 'a2', running: true, asked: 'u2' });
    expect(endedSince(before, seen)).toEqual([]);
    const ended = [...before.slice(0, 3), message('a2', 'assistant', 'cancelled')];
    expect(endedSince(ended, seen)).toEqual(['a2']);
    // The next one can come with that, and end as well.
    const next = [...ended, user('u3'), message('a3', 'assistant', 'running')];
    expect(endedSince(next, seen)).toEqual(['a2']);
    expect(endedSince([...ended, user('u3'), message('a3')], seen)).toEqual(['a2', 'a3']);
    // One nobody saw at work.
    expect(endedSince([...ended, user('u3'), message('a3')], lastSeen(ended))).toEqual(['a3']);
  });

  it('are none that had ended by then, nor any in a chat that is shown first', () => {
    const chat = [user('u1'), message('a1'), user('u2'), message('a2')];
    expect(endedSince(chat, lastSeen(chat))).toEqual([]);
    expect(endedSince(chat, undefined)).toEqual([]);
    expect(endedSince([], undefined)).toEqual([]);
    expect(lastSeen([])).toBeUndefined();
  });

  it('are none of a chat that was rewound, and not one that something stopped', () => {
    const chat = [user('u1'), message('a1'), user('u2'), message('a2')];
    expect(endedSince(chat.slice(0, 2), lastSeen(chat))).toEqual([]);
    const seen = { id: 'a2', running: true, asked: 'u2' };
    const failed = [...chat.slice(0, 3), message('a2', 'assistant', 'error')];
    expect(endedSince(failed, seen)).toEqual([]);
  });

  it('are the one that took the place of another that failed', () => {
    const chat = [user('u1'), message('a1', 'assistant', 'error')];
    const again = (status: string) => [user('u1'), message('b1', 'assistant', status)];
    expect(endedSince(again('complete'), lastSeen(chat))).toEqual(['b1']);
    expect(endedSince(again('running'), lastSeen(chat))).toEqual([]);
  });
});

describe('the words a reader is at, once they are told anew', () => {
  // Which block it is of those that say `now`, with this many of the first in view.
  const at = (texts: string[], first: number, now: string[], view = 3) => {
    const seen = texts.slice(first, first + view).map((_, i) => ({ at: first + i, offset: i }));
    const found = sameBlock({ texts, seen }, now);
    return found && [found.at, found.offset];
  };
  const work = ['Looking.', 'Results', 'Two fail.'];
  const words = ['Both pass now.', 'Results', 'Results', 'What is left', 'Nothing.'];

  it('are where they were, whatever folds above them and comes below', () => {
    expect(at(words, 1, words)).toEqual([1, 0]);
    for (let first = 0; first < words.length; first++)
      expect(at([...work, ...words], work.length + first, words)).toEqual([first, 0]);
    expect(at(words, 1, [...words, 'Results', 'Three.'])).toEqual([1, 0]);
  });

  it('are the one of several that say the same around which all is the same', () => {
    // With nothing else in view, as above a visual.
    expect(at(words, 1, words, 1)).toEqual([1, 0]);
    expect(at(words, 2, words, 1)).toEqual([2, 0]);
    const same = Array.from({ length: 40 }, () => 'The same.');
    expect(at([...work, ...same], work.length + 25, same)).toEqual([25, 0]);
    // The last paragraph was still being written.
    expect(
      at(['First.', 'Results', 'All th'], 1, ['First.', 'Results', 'All three.', 'Results']),
    ).toEqual([1, 0]);
  });

  it('are the first of those in view that is there still', () => {
    expect(at([...work, ...words], 1, words)).toEqual([0, 2]);
    expect(at(work, 0, ['Done.'])).toBeUndefined();
    expect(at([], 0, words)).toBeUndefined();
  });
});
