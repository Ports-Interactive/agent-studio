// A single real app-server record from the synthetic provider. The native
// decoder, chat file, relay, GPUI views and keyboard path all participate.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';
import { reachFile } from './visible-file.mjs';

export async function patches(driver) {
  const { page, name, input, saved, state, press, until, shot, send } = driver;
  const prompt = '[route-patches]';
  if (!page) {
    await send(prompt);
    await until(
      (s) => s.messages === 2 && !s.saving && s.outcome === 'complete',
      'Record changed files',
    );
  }
  const chat = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === prompt);
  assert(chat?.messages[1]);
  const reply = chat.messages[1];
  const files = reply.fileChanges.edits.flatMap((e) => e.files);
  assert.equal(files.length, 8);
  const patch = files.find((f) => f.path === 'src/00-routes.ts');
  const memory = files.find((f) => f.path.endsWith('/rail/departure.md'));
  assert.equal(patch.hunks[0].lines.length, 8192);
  assert.equal(patch.hunks[0].lines.at(-1), '+export const route8191 = 8191;');
  assert.equal(memory.hunks[0].newStart, 13);
  if (page) {
    if (!(await state()).drawer) await press('open-nav');
    await press('open-' + chat.id);
    await until(
      (s) => !s.drawer && s.controls['time-report-' + reply.id],
      'Load patch from the relay',
    );
  }
  const ids = (s, type) =>
    Object.keys(s.controls)
      .filter((k) => k.startsWith('work-' + type + '-'))
      .sort((a, b) => s.controls[a][1] - s.controls[b][1]);
  const has = (s, type) => ids(s, type).length > 0;
  const locate = async (type) => ids(await until((s) => has(s, type), 'Find ' + type), type)[0];
  const open = async (type) => {
    const id = await locate(type);
    await reachFile(driver, id);
    await press(id);
    await pause(210);
  };
  const key = async (value) => (page ? page.keyboard.press(value) : input(value.toLowerCase()));
  await until((s) => has(s, 'Files') && has(s, 'Memory'), 'Files and Memories available');
  await open('Memory');
  await until((s) => ids(s, 'File').length === 1, 'Show the memory record separately');
  await open('File');
  await until(
    (s) => has(s, 'DiffPage') && has(s, 'DiffFirst') && has(s, 'DiffLast'),
    'Show the complete memory hunk',
  );
  await reachFile(driver, await locate('DiffPage'));
  await shot('memory-diff');
  await open('Files');
  await until(
    (s) => ids(s, 'File').length === 5 && has(s, 'List') && !has(s, 'DiffPage'),
    'Initially show five file disclosures',
  );
  await open('List');
  await until((s) => ids(s, 'File').length === 7, 'Reveal all recorded paths');
  await open('List');
  await until((s) => ids(s, 'File').length === 5, 'Restore the shorter list');
  await open('File');
  await until((s) => has(s, 'DiffFirst') && !has(s, 'DiffLast'), 'The huge hunk starts at row one');
  await open('DiffPage');
  await shot('large-diff-start');
  await key('End');
  await until(
    (s) => !has(s, 'DiffFirst') && has(s, 'DiffLast'),
    'End reaches the last line of the inner diff',
  );
  const exposed = (s, end) => {
    const [, top, , h] = s.reader.bounds;
    const [, y, , height] = s.controls[ids(s, 'DiffPage')[0]];
    return end ? y + height <= top + h + 1 : y >= top - 1;
  };
  await until((s) => exposed(s, true), 'Show the final line above the composer');
  await shot('large-diff-end');
  await key('Home');
  await until((s) => has(s, 'DiffFirst') && !has(s, 'DiffLast'), 'Home returns to the first line');
  await until((s) => exposed(s, false), 'Show the first line below the toolbar');
  if (page) {
    // Only substitute the OS clipboard. The real selection must span thousands
    // of offscreen lines in both directions, without headers or line numbers.
    await page.evaluate(() => {
      window.patchCopies = [];
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: { writeText: async (text) => window.patchCopies.push(text) },
      });
    });
    const lines = patch.hunks[0].lines;
    const complete = lines.join('\n');
    const interior = lines.slice(64, -64).join('\n');
    const point = async (side) => {
      const current = await state();
      const [x, y, , h] = current.controls[ids(current, 'DiffPage')[0]];
      const [, top, , view] = current.reader.bounds;
      const low = Math.max(y + 35, top + 2);
      const high = Math.min(y + h - 12, top + view - 2);
      assert(high > low);
      return [x + (side ? 170 : 99), (low + high) / 2];
    };
    for (const reverse of [false, true]) {
      const start = await point(reverse);
      await page.mouse.move(...start);
      await page.mouse.down();
      try {
        await page.mouse.move(start[0] + (reverse ? -15 : 15), start[1], {steps:3});
        await key(reverse ? 'Home' : 'End');
        await until(
          (s) => has(s, reverse ? 'DiffFirst' : 'DiffLast'),
          'Drag across skipped lines',
        );
        await page.mouse.move(...(await point(!reverse)), {steps:3});
      } finally {
        await page.mouse.up();
      }
      await pause(120);
      await key('Control+c');
      await page.waitForFunction((n) => window.patchCopies.length > n, Number(reverse));
      const copy = await page.evaluate(() => window.patchCopies.at(-1));
      assert(copy.includes(interior), 'Preserve all interior lines of the patch');
      assert(complete.includes(copy), 'Copy only consecutive code with its original line breaks');
      if (!reverse) await shot('large-diff-selected');
      await key('Escape');
    }
  }
  await open('File');
  await until((s) => !has(s, 'DiffPage'), 'Closing the file releases the page');
  await open('ChatScope');
  await until((s) => ids(s, 'File').length === 5 && has(s, 'List'), 'Whole-chat file list');
  await open('List');
  await until((s) => ids(s, 'File').length === 7, 'Independently expand the chat scope');
  await open('ReplyScope');
  await until((s) => ids(s, 'File').length === 5, 'Return to the unchanged reply scope');
  await open('Memory');
  await until(
    (s) => has(s, 'DiffPage') && ids(s, 'File').length === 1,
    'Restore the memory disclosure',
  );
  assert.deepEqual(
    saved().chats.find((c) => c.id === chat.id).messages[1].fileChanges,
    reply.fileChanges,
  );
  console.log(
    name ?? 'Windows',
    '8192-line recorded file, separate memory, paging and retained scopes passed',
  );
}
