import { describe, expect, it } from 'vitest';
import { createSeenEnd } from './seen-end';

describe('the end a reader saw', () => {
  it('counts when more arrived while the wheel carried the chat there', () => {
    const end = createSeenEnd();
    end.note(5000, 0);
    end.down(5000, 2000);
    end.note(5040, 2080);
    end.note(5080, 2160);
    // On the way, at the end as it was, and past it.
    expect(end.reached(4900, 2100)).toBe(false);
    expect(end.reached(4998, 2200)).toBe(false);
    expect(end.reached(4998.67, 2200)).toBe(true);
    expect(end.reached(5060, 2200)).toBe(true);
  });

  it('counts when more arrived too shortly before the wheel for anyone to see it', () => {
    const end = createSeenEnd();
    end.note(5000, 0);
    end.note(5040, 1900);
    end.down(5040, 2000);
    expect(end.reached(5020, 2150)).toBe(true);
  });

  it('is the end of what was on screen when the reader asked to go on', () => {
    const end = createSeenEnd();
    end.note(5000, 0);
    // A long block the reader now begins to read.
    end.note(8000, 1500);
    end.down(8000, 2000);
    expect(end.reached(5100, 2150)).toBe(false);
    expect(end.reached(8000, 2150)).toBe(true);
  });

  it('is known as the reader asks, though nothing reported it', () => {
    const end = createSeenEnd();
    // Space held below the end, which scrolling up through it took away.
    end.note(5300, 0);
    end.down(5000, 2000);
    end.note(5040, 2080);
    expect(end.reached(4990, 2150)).toBe(false);
    expect(end.reached(5000, 2150)).toBe(true);
  });

  it('moves on with each turn of the wheel', () => {
    const end = createSeenEnd();
    end.note(5000, 0);
    end.down(5000, 1000);
    end.note(8000, 1100);
    end.down(8000, 1400);
    expect(end.reached(5200, 1450)).toBe(false);
  });

  it('counts an end that came closer meanwhile', () => {
    const end = createSeenEnd();
    end.note(5000, 0);
    end.down(5000, 1000);
    end.note(4700, 1050);
    end.note(4740, 1100);
    expect(end.reached(4700, 1150)).toBe(true);
  });

  it('needs a reader who asked to go down a moment ago', () => {
    const end = createSeenEnd();
    end.note(5000, 0);
    end.note(5040, 900);
    // Nobody asked: content above the view that grows moves the position down too.
    expect(end.reached(5010, 950)).toBe(false);
    end.down(5040, 1000);
    expect(end.reached(5010, 1200)).toBe(true);
    expect(end.reached(5010, 2100)).toBe(false);
  });

  it('is given up when the reader turns back', () => {
    const end = createSeenEnd();
    end.note(5000, 0);
    end.down(5000, 1000);
    end.note(5040, 1050);
    end.up();
    expect(end.reached(5010, 1100)).toBe(false);
  });

  it('moves with what the reader sees as the chat becomes narrower', () => {
    const end = createSeenEnd();
    end.note(5000, 0);
    end.down(5000, 1000);
    // At 4950, on their way to the end, when its text takes a third more room.
    end.moved(1650);
    end.note(6667, 1060);
    expect(end.reached(6600, 1100)).toBe(false);
    expect(end.reached(6650, 1150)).toBe(true);
    // Far above it, the same turn of the wheel leaves them there, though beyond where it was.
    const above = createSeenEnd();
    above.note(5000, 0);
    above.down(5000, 1000);
    above.moved(1500);
    above.note(6667, 1060);
    expect(above.reached(6100, 1150)).toBe(false);
  });

  it('is not one that what the reader opened moved on', () => {
    const end = createSeenEnd();
    end.note(5000, 0);
    end.toggled(1000);
    end.note(5060, 1005);
    // What they opened loads, and they go on into it at once.
    end.note(5400, 1080);
    end.down(5400, 1150);
    expect(end.reached(5160, 1250)).toBe(false);
    expect(end.reached(5400, 1250)).toBe(true);
    // The reply writes on as before.
    end.note(5440, 1600);
    end.down(5440, 1700);
    expect(end.reached(5410, 1800)).toBe(true);
  });

  it('is never the end of another chat', () => {
    const end = createSeenEnd();
    end.note(500, 0);
    end.down(500, 950);
    end.clear();
    end.note(5000, 1005);
    expect(end.reached(5000, 1010)).toBe(false);
    end.down(5000, 1020);
    expect(end.reached(2000, 1030)).toBe(false);
    // A chat just opened writes on too.
    end.note(5040, 1100);
    expect(end.reached(5010, 1200)).toBe(true);
  });

  it('remembers the end for as long as a scroll to it can take', () => {
    const end = createSeenEnd();
    end.note(0, 0);
    // A reply that writes all the while, forty pixels every tenth of a second.
    for (let step = 1; step <= 100; step++) end.note(step * 40, step * 100);
    end.down(90 * 40, 9000);
    expect(end.reached(88 * 40, 9950)).toBe(true);
    expect(end.reached(88 * 40 - 3, 9950)).toBe(false);
  });
});
