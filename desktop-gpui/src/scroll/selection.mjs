// This browser context was created by workspace-native.mjs for a synthetic
// workspace. Stub only the browser clipboard sink. Selection, layout, keyboard,
// virtual row projection and copy all use the production GPUI path.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';

export async function selectAcrossRows({ page, until, press, select, key, shot, f, name }) {
  await page.evaluate(() => {
    window.readingCopies = [];
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: async (text) => window.readingCopies.push(text) },
    });
  });
  const state = async () => until((s) => s.reader?.runs?.length, 'Measured selectable runs');
  const point = (s, index, fromEnd = false) => {
    const [, top, , height] = s.reader.bounds;
    const hits = s.reader.runs.filter(
      ([row, x, y, w, h]) =>
        row === index &&
        w > 10 &&
        h > 8 &&
        y + Math.min(h / 2, 11) > top &&
        y + Math.min(h / 2, 11) < top + height,
    );
    if (!hits.length) return;
    const [, x, y, w, h] = fromEnd ? hits.at(-1) : hits[0];
    return [x + (fromEnd ? Math.min(105, w - 3) : 5), y + Math.min(h / 2, 11)];
  };
  async function copied() {
    const old = await page.evaluate(() => window.readingCopies.length);
    await page.keyboard.press('Control+c');
    await page.waitForFunction((n) => window.readingCopies.length > n, old, { timeout: 6500 });
    return page.evaluate(() => window.readingCopies.at(-1));
  }
  const edge = async (label, ix) => {
    await key(label);
    return await until(
      (s) => s.reader?.runs && point(s, ix) && s.controls['reading-row-' + ix],
      label + ' row ' + ix,
    );
  };
  async function selectFromTo(start, end) {
    const last = f.long.messages.length - 1;
    const first = await edge(start, start === 'Home' ? 0 : last);
    const a = point(first, start === 'Home' ? 0 : last, start === 'End');
    await page.mouse.move(...a);
    await page.mouse.down();
    try {
      await page.mouse.move(a[0] + (start === 'Home' ? 18 : -18), a[1], { steps: 3 });
      await until((s) => s.reader.selected, 'Press and drag text');
      const next = await edge(end, end === 'Home' ? 0 : last);
      const b = point(next, end === 'Home' ? 0 : last, end === 'End');
      await page.mouse.move(...b, { steps: 3 });
    } finally {
      await page.mouse.up();
    }
    await until((s) => s.reader.selected, 'Selection survives a jump across 997 turns');
    await pause(120);
    const value = await copied();
    let ix = -1;
    for (let n = 2; n <= 996; n++) {
      const user = value.indexOf('Check the measurements for station ' + n + '.', ix + 1);
      assert(user > ix, 'Missing or out-of-order prompt ' + n);
      const answer = value.indexOf('Station ' + n + '. The sampling station was quiet.', user + 1);
      assert(answer > user, 'Missing or out-of-order answer ' + n);
      ix = answer;
    }
    assert(!value.includes('Shift log') && !value.includes('Agent Studio'));
    await shot('reading-select-' + start.toLowerCase());
    await page.keyboard.press('Escape');
    await until((s) => !s.reader.selected, 'Escape clears the transcript selection');
  }
  await select(f.long);
  await selectFromTo('Home', 'End');
  await selectFromTo('End', 'Home');
  await select(f.code);
  const first = await edge('Home', 0);
  const a = point(first, 0);
  await page.mouse.move(...a);
  await page.mouse.down();
  try {
    await page.mouse.move(a[0] + 22, a[1], { steps: 3 });
    const next = await edge('End', f.code.messages.length - 1);
    await page.mouse.move(...point(next, f.code.messages.length - 1, true), { steps: 4 });
  } finally {
    await page.mouse.up();
  }
  await until((s) => s.reader.selected, 'Code and image-adjacent Markdown range');
  const value = await copied();
  assert(
    value.includes('São Paulo') &&
      value.includes('const train = 17;') &&
      value.includes('Late departure.'),
  );
  for (const line of [
    'Continue into the next section.',
    'Change from Platform 2.',
    'Two stops left.',
  ])
    assert(value.includes(line), 'Skipped adjacent turns must not be paired or dropped');
  assert(!value.includes('hidden-image') && !value.includes('**') && !value.includes('~~~'));
  await select(f.latest);
  assert(!(await state()).reader.selected, 'Selections belong to the selected chat');
  console.log(
    name,
    'virtual forward/backward selection, Markdown, code, image exclusion and Escape passed',
  );
}

// Hidden desktop input sends only messages to the fixture's verified HWND.
// A drag uses physical pixels. Never read or alter the Windows clipboard.
export async function selectVisibleRows({ f, select, key, until, input, shot }) {
  await select(f.long);
  await key('Home');
  const find = (s) => s.reader?.runs?.find(([row, x, y, w, h]) => row === 0 && w >= 20 && h > 8);
  const s = await until(
    (f) => f.feed.first === 0 && find(f) && f.controls['reading-row-1'],
    'Select the first displayed prompt',
  );
  const [, x, y, w, h] = find(s);
  const [, top, , height] = s.reader.bounds;
  const start = y + Math.min(h / 2, 11);
  const end = top + height - 18;
  assert(end > start + 80);
  input('drag', x + w * 0.45, start, Math.round((end - start) * s.scale));
  await until((s) => s.reader.selected, 'Span native transcript rows');
  await shot('reading-select');
  input('escape');
  await until((s) => !s.reader.selected, 'Escape clears native selection');
  await select(f.latest);
}
