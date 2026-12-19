// Keep the system clipboard untouched. Both endpoints come from measured
// GPUI rows; a hand-selected range is copied through the actual shortcut.
import assert from 'node:assert/strict';

export async function selectSource({ page, source, until, wheel, shot }) {
  const lines = source.split('\n');
  const first = lines.findIndex((text) => text.trimStart().startsWith('Start of range'));
  const last = lines.findIndex((text) => text.startsWith('End of range'));
  assert(first > 0 && last > first + 3);
  await page.evaluate(() => {
    window.sourceCopies = [];
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: async (text) => window.sourceCopies.push(text) },
    });
  });
  const locate = (state, predicate) => {
    const runs = state.viewer.sourceView?.runs ?? [];
    return runs.find(
      ([row, x, y, w, h]) =>
        predicate(row) &&
        x > 0 &&
        w > 40 &&
        x + w < state.width - 4 &&
        y > 145 &&
        h > 8 &&
        y + h < state.height - 35,
    );
  };
  const measured = async (predicate) => {
    const s = await until((s) => locate(s, predicate), 'Locate a visible source row');
    return locate(s, predicate);
  };
  async function drag(a, to, reverse, movement = 0) {
    const start = (row, right) => {
      const [, x, y, w, h] = row;
      return [right ? x + w - 0.5 : x + 0.5, y + h / 2];
    };
    const [x, y] = start(a, reverse);
    let b;
    await page.mouse.move(x, y);
    await page.mouse.down();
    try {
      await page.mouse.move(x + (reverse ? -22 : 22), y, { steps: 3 });
      await until((s) => s.viewer.sourceView?.selected, 'Begin dragging source text');
      if (movement) await wheel(0, movement);
      b = await measured(to);
      await page.mouse.move(...start(b, !reverse), { steps: 4 });
    } finally {
      await page.mouse.up();
    }
    await until((s) => s.viewer.sourceView?.selected, 'Keep selection after release');
    await page.keyboard.press('Control+c');
    await page.waitForFunction(() => window.sourceCopies.length > 0, undefined, { timeout: 6500 });
    const copied = await page.evaluate(() => window.sourceCopies.shift());
    const [from, through] = reverse ? [b[0], a[0]] : [a[0], b[0]];
    assert(through > from);
    const expected = lines
      .slice(from, through + 1)
      .join('\n')
      .replace(/\r$/, '');
    assert.equal(copied, expected, 'Copy exact source between rows ' + from + ' and ' + through);
  }
  try {
    const head = await measured((i) => i === first);
    const tail = await measured((i) => i === last);
    await drag(head, (i) => i === last, false);
    await drag(tail, (i) => i === first, true);
    await drag(head, (i) => i > first + 60, false, 2800);
    await shot('artifact-selected');
    const farther = await measured((i) => i > first + 60);
    await drag(farther, (i) => i === first, true, -100000);
    await page.mouse.click(head[1] + 12, head[2] + head[4] / 2);
    await until(
      (s) => s.viewer.sourceView?.y === 0 && !s.viewer.sourceView.selected,
      'Deselect and return to the first line',
    );
  } finally {
    await page.evaluate(() => {
      delete navigator.clipboard;
      delete window.sourceCopies;
    });
  }
}
