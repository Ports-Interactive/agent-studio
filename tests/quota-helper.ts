import { expect, type Locator } from '@playwright/test';

/**
 * A limit's bar as it is painted (LimitBar.svelte): gray up to where what is used and what is
 * expected by now agree, and from there on the color of its pace, solid where too much is used and
 * clear where there is room.
 */
export async function expectGap(
  bar: Locator,
  { used, expected, tone }: { used: number; expected: number; tone: 'good' | 'steady' | 'watch' },
) {
  await bar.scrollIntoViewIfNeeded();
  const painted = await bar.evaluate((bar, tone) => {
    const whole = bar.getBoundingClientRect();
    const share = (x: number) => ((x - whole.left) / whole.width) * 100;
    const probe = document.body.appendChild(document.createElement('i'));
    probe.style.color = `var(--pace-${tone})`;
    const ink = getComputedStyle(probe).color;
    probe.remove();
    return ['used', 'over', 'room'].flatMap((name) => {
      const part = bar.querySelector(`.${name}`);
      if (!part) return [];
      const { left, right } = part.getBoundingClientRect();
      const style = getComputedStyle(part);
      const seen = document.elementFromPoint((left + right) / 2, whole.top + whole.height / 2);
      return {
        name,
        from: share(left),
        to: share(right),
        inColor: (name === 'room' ? style.borderRightColor : style.backgroundColor) === ink,
        seen: seen === part,
      };
    });
  }, tone);
  const over = used > expected;
  expect(painted.map((part) => part.name)).toEqual(['used', over ? 'over' : 'room']);
  const [gray, gap] = painted;
  // A hair stays free between the gray and what is over it.
  expect(Math.abs(gray.to - Math.min(used, expected))).toBeLessThan(1);
  expect(Math.abs(gap.from - Math.min(used, expected))).toBeLessThan(2.5);
  expect(Math.abs(gap.to - Math.max(used, expected))).toBeLessThan(1);
  expect(gray.inColor).toBe(false);
  expect(gap.inColor).toBe(true);
  expect(painted.every((part) => part.seen)).toBe(true);
}
