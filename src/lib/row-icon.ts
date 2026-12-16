import type { PcMark } from './pc-reservations';

/**
 * The one icon of a chat's row in the sidebar (requested 2026-12-16: "I'm not sure I like multiple
 * icons, why it shows a hourglass together with other icons?", after a row could show an hourglass,
 * a hammer and a flag side by side). Everything else the chat does still reads on hover and in its
 * running reply's cards.
 */
export type RowIcon =
  | PcMark
  | { kind: 'compacting' | 'snoozed' | 'limited' | 'monitor' | 'resting' };

/** Something the chat has under way on this computer, its own measurement included. */
const runs = (mark: PcMark) =>
  mark.kind === 'reserving' ? !!mark.measuring : mark.kind !== 'waiting' && mark.kind !== 'turn';

/**
 * Which icon a row shows, of what its chat does and waits for. While its reply waits for your answer
 * the question mark in its running time's place is the one. Then, the first that holds: the running
 * reply compacts its context; you snoozed the chat; a usage limit holds it back; something of its own
 * runs here, what began first of several, so the icon stays until that ends; a Monitor of its own
 * still watches; it waits for the computer, a build slot, room or its turn, so that an hourglass
 * says nothing of its own runs; its agent rests between two checks (persistent-mode.ts), whose moon
 * stands in the running time's place as the question mark does; it holds a turn.
 */
export function rowIcon(row: {
  /** Where the chat stands with this computer, what runs first (`pcMarks`). */
  marks: readonly PcMark[];
  asking?: boolean;
  compacting?: boolean;
  snoozed?: boolean;
  limited?: boolean;
  monitored?: boolean;
  resting?: boolean;
}): RowIcon | undefined {
  if (row.asking) return undefined;
  if (row.compacting) return { kind: 'compacting' };
  if (row.snoozed) return { kind: 'snoozed' };
  if (row.limited) return { kind: 'limited' };
  const running = row.marks.find(runs);
  if (running) return running;
  if (row.monitored) return { kind: 'monitor' };
  const [standing] = row.marks;
  return row.resting && (!standing || standing.kind === 'turn') ? { kind: 'resting' } : standing;
}
