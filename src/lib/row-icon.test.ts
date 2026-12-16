import { describe, expect, it } from 'vitest';
import type { PcMark } from './pc-reservations';
import { rowIcon } from './row-icon';

const mark = (kind: PcMark['kind'], measuring?: boolean): PcMark => ({
  kind,
  measuring,
  title: kind,
});

// Requested 2026-12-16: "I'm not sure I like multiple icons, why it shows a hourglass together with
// other icons?"
describe('the one icon of a chat’s row', () => {
  it('shows what runs before what the chat waits for, and a held turn only beside neither', () => {
    const [hammer, flask, hourglass, flag] = [
      mark('build'),
      mark('tests'),
      mark('waiting'),
      mark('turn'),
    ];
    expect(rowIcon({ marks: [hammer, flask, hourglass, flag] })).toBe(hammer);
    expect(rowIcon({ marks: [hourglass, flag] })).toBe(hourglass);
    expect(rowIcon({ marks: [flag] })).toBe(flag);
    expect(rowIcon({ marks: [] })).toBeUndefined();
    // Its measurement runs once its window opened; until then the gauge waits, as an hourglass does.
    const [measuring, reserving] = [mark('reserving', true), mark('reserving')];
    expect(rowIcon({ marks: [measuring, flag] })).toBe(measuring);
    expect(rowIcon({ marks: [reserving, flag] })).toBe(reserving);
    expect(rowIcon({ marks: [hammer, reserving] })).toBe(hammer);
  });

  it('shows a Monitor that still watches after what runs and before what the chat waits for', () => {
    const monitored = { monitored: true };
    expect(rowIcon({ ...monitored, marks: [] })).toEqual({ kind: 'monitor' });
    expect(rowIcon({ ...monitored, marks: [mark('build')] })?.kind).toBe('build');
    for (const kind of ['reserving', 'waiting', 'turn'] as const)
      expect(rowIcon({ ...monitored, marks: [mark(kind)] }), kind).toEqual({ kind: 'monitor' });
  });

  it('shows a rest once nothing of the chat runs and it waits for nothing here', () => {
    const resting = { resting: true };
    expect(rowIcon({ ...resting, marks: [] })).toEqual({ kind: 'resting' });
    expect(rowIcon({ ...resting, marks: [mark('turn')] })).toEqual({ kind: 'resting' });
    // A build it left running, or its own place in line, says more of the chat.
    for (const kind of ['build', 'reserving', 'waiting'] as const)
      expect(rowIcon({ ...resting, marks: [mark(kind), mark('turn')] })?.kind).toBe(kind);
    expect(rowIcon({ ...resting, marks: [], asking: true })).toBeUndefined();
  });

  it('shows a compaction, a snooze and a usage limit alone, and a question in place of any', () => {
    const marks = [mark('build'), mark('waiting'), mark('turn')];
    expect(rowIcon({ marks, compacting: true })).toEqual({ kind: 'compacting' });
    // A build left running does not hide that its chat stopped at a limit.
    expect(rowIcon({ marks, limited: true, monitored: true })).toEqual({ kind: 'limited' });
    expect(rowIcon({ marks: [], snoozed: true, limited: true })).toEqual({ kind: 'snoozed' });
    // The question mark stands where the reply's time would.
    expect(rowIcon({ marks, asking: true, compacting: true })).toBeUndefined();
  });
});
