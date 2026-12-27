import { describe, expect, it } from 'vitest';
import { rowStands } from './row-stand';

describe('how a row stands', () => {
  it('steps back while its chat works by itself', () => {
    expect(rowStands({ works: true, listed: true })).toBe('at-work');
    // What it told its user on the way changes nothing: it goes on.
    expect(rowStands({ works: true, ended: true, listed: true })).toBe('at-work');
  });

  it("stands out once it is its user's turn, in the colour of what that is", () => {
    expect(rowStands({ asks: true, works: true, listed: true })).toBe('yours is-needs');
    expect(rowStands({ ended: true, listed: true })).toBe('yours is-done');
    expect(rowStands({ ended: true, failed: true, listed: true })).toBe('yours is-bad');
    expect(rowStands({ listed: true })).toBe('yours');
  });

  it('leaves one that does nothing outside the chats in use as it was', () => {
    expect(rowStands({})).toBe('');
    expect(rowStands({ works: false, asks: false, ended: false })).toBe('');
  });
});
