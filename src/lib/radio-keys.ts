/**
 * The radio a key moves to from `current` (-1 while none is chosen) in a group of `count`: arrows
 * step around the group, Home and End go to its ends. Other keys move to none.
 */
export function radioStep(key: string, current: number, count: number): number | undefined {
  if (!count) return;
  if (key === 'Home') return 0;
  if (key === 'End') return count - 1;
  if (key === 'ArrowRight' || key === 'ArrowDown') return (current + 1) % count;
  if (key === 'ArrowLeft' || key === 'ArrowUp') return (Math.max(0, current) + count - 1) % count;
}
