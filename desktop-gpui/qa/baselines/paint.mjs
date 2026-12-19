// Prove the requested screen actually appeared on Windows, including
// during a slow initial render. Inspect the full PrintWindow output.
import { createRequire } from 'node:module';
import { join, dirname } from 'node:path';
import fs from 'node:fs';
const require = createRequire(import.meta.url);
// PNG is bundled in the same Playwright dependency as the browser suite.
const { PNG } = require(
  join(dirname(require.resolve('playwright-core/package.json')), 'lib', 'utilsBundle.js'),
);

export function changedFeed(before, after) {
  const a = PNG.sync.read(before),
    b = PNG.sync.read(after);
  if (a.width !== 390 || b.width !== 390 || a.height !== 844 || b.height !== 844)
    throw Error('Use the phone viewport');
  let moved = 0;
  for (let y = 117; y < 615; y++)
    for (let x = 15; x < 375; x++) {
      const i = (y * a.width + x) * 4;
      if (Math.abs(a.data[i + 1] - b.data[i + 1]) > 40) moved++;
    }
  return moved;
}

export function visible(path, scale) {
  const { width, height, data } = PNG.sync.read(fs.readFileSync(path));
  const left = (width - 1200 * scale) / 2;
  function count(x, y, w, h, test) {
    let hits = 0,
      right = -1;
    for (let i = x; i < x + w; i++)
      for (let j = y; j < y + h; j++) {
        const offset = (Math.round(left + i * scale) + Math.round(j * scale) * width) * 4;
        if (offset < 0 || offset >= width * height * 4) throw Error('Unexpected display bounds');
        if (test(data[offset], data[offset + 1], data[offset + 2])) {
          hits++;
          right = i;
        }
      }
    return { hits, right };
  }
  const bright = (r, g, b) => r > 127 && g > 137 && b > 139;
  const title = count(249, 8, 216, 32, bright);
  const body = count(253, 268, 727, 144, bright);
  const badge = count(655, 198, 120, 141, (r, g, b) => b > 210 && b - r > 58 && g > 130);
  const icons = count(17, 205, 39, 77, (r, g, b) => r > 180 && g < 178 && b < 115);
  // The two titles were deliberately chosen with very different widths.
  // Test a non-empty body as well. A loading card cannot end the wait.
  const welcome = badge.hits > 1400 && title.right > 335 && title.right < 374;
  const chat = badge.hits < 240 && body.hits > 300 && title.hits > 85;
  return {
    welcome,
    history: welcome && icons.hits > 12,
    first: chat && title.right > 373,
    second: chat && title.right < 350,
    title,
    body,
    badge,
    icons,
  };
}

// Only bright uninterrupted ink in the transcript, excluding controls,
// progress indicators and the colored account rail. A solid row in the
// synthetic answer gives both backends the same visible milestone.
export function deliveryWidth(path, scale) {
  const { width, height, data } = PNG.sync.read(fs.readFileSync(path));
  const start = Math.round(width / 2 - 294 * scale);
  let longest = 0;
  for (let y = Math.round(105 * scale); y < Math.min(height, Math.round(541 * scale)); y++) {
    let ink = 0;
    for (let x = start; x < start + 680 * scale; x++) {
      const n = (y * width + x) * 4;
      if (data[n] > 130 && data[n + 1] > 130 && data[n + 2] > 130) {
        ink++;
        longest = Math.max(longest, ink);
      } else ink = 0;
    }
  }
  return longest / scale;
}
