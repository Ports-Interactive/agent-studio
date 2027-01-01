import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { regular, small } from './brand-marks.json';

// The page and the window draw it by the file itself. The icons are made of that by scripts/brand-icons.mjs, and the
// design's page of 2.0, which opens from the disk, has a copy.
it('is the mark that the icons and the design of 2.0 show', () => {
  for (const [file, ...marks] of [
    ['static/agent-studio.svg', regular],
    ['static/favicon.svg', small],
    ['native/pictures/mock/page/side.js', regular, small],
  ] as const) {
    const shows = readFileSync(file, 'utf8');
    for (const { kite, wings } of marks)
      expect(
        [kite, wings].filter((d) => !shows.includes(d)),
        file,
      ).toEqual([]);
  }
});
