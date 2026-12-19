// Check real Windows pixels from qa/baselines/native.mjs. Pass one directory
// for a combined pair, or two directories for separately staged captures.
// This never launches either app and never reads a workspace.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { basename, join, resolve } from 'node:path';
import { ink } from './identity.mjs';

const { PNG } = createRequire(import.meta.url)('playwright-core/lib/utilsBundle');

function sample(dir, app, state) {
  const folder = resolve(dir);
  assert(/^native-pair-[a-zA-Z0-9]{6}$/.test(basename(folder)));
  assert.equal(
    readFileSync(join(folder, '.studio-reference'), 'utf8').trim(),
    'agent-studio/benchmark/1',
  );
  const image = PNG.sync.read(readFileSync(join(folder, app + '-' + state + '.png')));
  const scale = Math.round((image.width / 1200) * 8) / 8;
  const left = (image.width - 1200 * scale) / 2;
  const top = image.height - 760 * scale - left;
  assert(
    scale >= 1 && left >= 0 && left < 12 * scale && Math.abs(top) < 6 * scale,
    'Expected 1200 × 760 Windows baseline with the invisible resize frame',
  );
  const area = (x1, y1, x2, y2, luma) =>
    ink(
      image,
      Math.round(left + x1 * scale),
      Math.round(top + y1 * scale),
      Math.round(left + x2 * scale),
      Math.round(top + y2 * scale),
      luma,
    );
  const ui = {
    mark: area(14, 8, 42, 43, 76),
    wordmark: area(42, 8, 143, 43, 65),
    agent: area(23, 60, 90, 83, 97),
    workflow: area(105, 60, 194, 83, 97),
    search: area(40, 106, 210, 132, 78),
    pinned: area(34, 193, 96, 215, 69),
    account: area(12, 218, 35, 247, 92),
    first: area(55, 218, 213, 247, 116),
    second: area(55, 249, 213, 279, 116),
    project: area(50, 323, 150, 347, 116),
  };
  for (const [key, box] of Object.entries(ui))
    assert(box?.w > 4 * scale && box.h > 5 * scale, app + ' missing ' + key);
  // A stray gap between the separately weighted halves of "agentstudio"
  // appeared at 150% when each half was independently positioned.
  const seam = ui.wordmark.x + 40 * scale;
  let gap = 0,
    longest = 0;
  for (let col = Math.floor(seam - 2 * scale); col < seam + 5 * scale; ++col) {
    const filled = ink(image, col, ui.wordmark.y, col + 1, ui.wordmark.y + ui.wordmark.h, 60);
    gap = filled ? 0 : gap + 1;
    longest = Math.max(longest, gap);
  }
  return { scale, left, top, ui, gap: longest };
}

const [base, current = base] = process.argv.slice(2);
assert(base, 'Provide the native-pair directory from the hidden desktop journey');
for (const state of ['history', 'warm-history']) {
  const a = sample(base, 'tauri', state),
    b = sample(current, 'gpui', state);
  assert.equal(a.scale, b.scale);
  const scale = a.scale;
  console.log(state, scale, JSON.stringify({ tauri: a.ui, gpui: b.ui, gaps: [a.gap, b.gap] }));
  const near = (actual, expected, tolerance, label) =>
    assert(
      Math.abs(actual - expected) <= tolerance * scale,
      label + ' was ' + actual + ', expected ' + expected,
    );
  for (const key of Object.keys(a.ui)) {
    const before = a.ui[key],
      after = b.ui[key];
    near(after.x - b.left, before.x - a.left, 2, key + ' x');
    near(after.y - b.top, before.y - a.top, 3, key + ' y');
    near(after.w, before.w, key === 'first' || key === 'search' ? 5 : 3, key + ' width');
    near(after.h, before.h, 2, key + ' height');
  }
  near(b.ui.second.y - b.ui.first.y, a.ui.second.y - a.ui.first.y, 2, 'Row spacing');
  assert(b.gap <= Math.max(a.gap, Math.ceil(scale)), 'Wordmark must read as one word');
}
console.log('Native caption and sidebar match the reference dimensions');
