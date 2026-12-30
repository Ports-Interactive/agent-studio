import type { Locator } from '@playwright/test';

/**
 * How a chat's row stands (src/lib/row-stand.ts), as it is drawn: the token its name is of, the one of
 * the mark on its icon, which is hollow where what the chat came to was read, and whether a light lies
 * beside it.
 */
export const stands = (row: Locator) =>
  row.evaluate((row) => {
    const probe = row.parentElement!.appendChild(document.createElement('span'));
    const token = (color: string, names: string[]) =>
      names.find((name) => {
        probe.style.color = `var(${name})`;
        return getComputedStyle(probe).color === color;
      }) ?? color;
    const mark = row.querySelector(':scope > .row-mark');
    const own = {
      name: token(getComputedStyle(row.querySelector('.row-title')!).color, [
        '--text',
        '--text-secondary',
        '--row-works',
        '--row-waits',
      ]),
      mark: !mark
        ? ''
        : mark.classList.contains('hollow')
          ? 'hollow'
          : token(getComputedStyle(mark).backgroundColor, [
              '--row-done',
              '--row-asks',
              '--row-bad',
            ]),
      lit: !!row.parentElement!.querySelector(':scope > .row-light'),
    };
    probe.remove();
    return own;
  });

/** One that works by itself, one that goes on once what it waits for is there, and the others. */
export const atWork = { name: '--row-works', mark: '', lit: false };
export const waits = { name: '--row-waits', mark: '', lit: false };
export const done = { name: '--text', mark: '--row-done', lit: true };
export const asks = { name: '--text', mark: '--row-asks', lit: true };
export const failed = { name: '--text', mark: '--row-bad', lit: true };
export const read = { name: '--text', mark: 'hollow', lit: true };
