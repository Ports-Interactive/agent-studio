import type { Locator } from '@playwright/test';

/**
 * How a chat's row stands (src/lib/row-stand.ts), as it is drawn: the tokens its name and what it lies
 * on are of, and how much of its icon shows.
 */
export const stands = (row: Locator) =>
  row.evaluate((row) => {
    const probe = row.parentElement!.appendChild(document.createElement('span'));
    const token = (color: string, names: string[]) =>
      names.find((name) => {
        probe.style.color = `var(${name})`;
        return getComputedStyle(probe).color === color;
      }) ?? color;
    const { color, backgroundImage } = getComputedStyle(row);
    const ground = /linear-gradient\((rgba?\([^)]*\))/.exec(backgroundImage)?.[1];
    const own = {
      name: token(color, ['--text', '--text-secondary', '--text-muted', '--text-quiet']),
      ground: ground ? token(ground, ['--info-soft', '--warning-soft', '--danger-soft']) : '',
      icon: +getComputedStyle(row.querySelector('.chat-uses')!).opacity,
    };
    probe.remove();
    return own;
  });

/** One that works by itself, and one whose turn is its user's. */
export const atWork = { name: '--text-quiet', ground: '', icon: 0.42 };
export const yours = { name: '--text', ground: '', icon: 1 };
