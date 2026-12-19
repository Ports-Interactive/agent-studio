import assert from 'node:assert/strict';
import { readFileSync, readdirSync, renameSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { expect } from '@playwright/test';
import { placed } from './position.mjs';
import { preferences } from './preferences.mjs';
import { reachFile } from './visible-file.mjs';

export async function workbook(driver) {
  const { name, state, profile, saved, until, page, type, press, shot, fileButton } = driver;
  const { select, newChat } = preferences(driver);
  assert.equal(readFileSync(join(profile, '.studio-gpui'), 'utf8').trim(), 'agent-studio/2');
  if ((await state()).messages) await newChat();
  await select('codex');
  const prompt = '[workbook] ' + name;
  await type(prompt);
  await press('submit');
  const end = await until(
    (s) => s.messages === 2 && !s.running && !s.saving && s.outcome !== 'running',
    'Deliver a guide, stations and workbook',
    45000,
  );
  assert.equal(end.outcome, 'complete');
  let chat;
  await until(() => {
    try {
      chat = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === prompt);
      return chat?.messages[1]?.status === 'complete';
    } catch (e) {
      if (e.code !== 'ENOENT') throw e;
    }
  }, 'Keep the original file records');
  const message = chat.messages[1];
  const [group] = message.extraSentFiles;
  assert.deepEqual(
    group.files.map((f) => f.name),
    ['Trail notes.md', 'Stations.tsv', 'Trails.xlsx'],
  );
  assert(group.files[0].bytes > 16384);
  const key = (i) => 'open-files-' + message.id + '-trail-' + i;
  const frame = () => page.frameLocator('[data-studio-surface]:visible > iframe');
  const wait = { timeout: 25000 };
  for (const i of [2, 1, 0]) {
    const target = await reachFile(driver, key(i));
    const previews = (await state()).viewer.previews;
    assert(previews.tiles.includes(target) && previews.loaded && !previews.errors);
    await shot('preview-trail-' + i);
    await press(target);
    const view = await until(
      (s) =>
        s.viewer.loaded &&
        s.viewer.files &&
        s.viewer.position?.index === i &&
        !s.controls['document-close'],
      'Read ' + group.files[i].name,
      30000,
    );
    assert.equal(view.viewer.errors, 0);
    assert.equal(view.viewer.position.total, 3);
    if (page) {
      await expect(frame().locator('header strong')).toHaveText(group.files[i].name);
      if (i === 2) await spreadsheet(frame());
      if (i === 1) {
        const table = frame().getByRole('table');
        await expect(table).toContainText('São Luís', wait);
        await expect(table).toContainText('東京');
        await expect(table.locator('.numeric')).toHaveText(['-3.6e2', '25%']);
        await expect(frame().getByRole('tablist')).toHaveCount(0);
      }
      if (i === 0) {
        const tail = frame().getByRole('heading', { name: 'The last lighthouse', exact: true });
        await expect(tail).toHaveCount(1, wait);
        await tail.scrollIntoViewIfNeeded();
        await expect(tail).toBeInViewport();
        await expect(frame().locator('article')).toContainText('End of the trail.');
      }
    } else await pause(850);
    await shot('full-trail-' + i);
    if (page) await frame().getByRole('button', { name: 'Close', exact: true }).tap();
    else await fileButton();
    await until((s) => !s.viewer.visible && !s.viewer.modal, 'Dismiss the whole file');
  }

  // Return to this exact reading position with a retained file temporarily missing.
  await newChat();
  await until((s) => s.viewer.previews.visible === 0, 'Release the card on switch');
  assert.match(group.runId, /^[a-f0-9-]{36}$/i);
  const run = join(profile, 'tool-output', group.runId);
  const needle = 'file-' + group.files[0].index + '.';
  const paths = readdirSync(run, { recursive: true }).filter((f) =>
    f.split(/[\\/]/).at(-1).startsWith(needle),
  );
  assert.equal(paths.length, 1);
  const original = join(run, paths[0]);
  assert.equal(readFileSync(original).length, group.files[0].bytes);
  renameSync(original, original + '.test');
  try {
    if (page) await press('open-nav');
    await press('open-' + chat.id);
    const missing = await until(
      (s) => s.controls['retry-' + key(0)] && !s.drawer,
      'Report missing document',
      25000,
    );
    assert.equal(missing.viewer.previews.errors, 1);
    await shot('trail-missing');
  } finally {
    renameSync(original + '.test', original);
  }
  const retry = await reachFile(driver, 'retry-' + key(0));
  await placed(until, retry);
  await press(retry);
  await until((s) => s.viewer.previews.errors === 0 && !s.controls[retry], 'Dismiss the error');
  await reachFile(driver, key(0));
  await shot('trail-restored');
  await newChat();
  console.log(name, 'Markdown head, TSV, two-sheet workbook, release and retry passed');
}

async function spreadsheet(frame) {
  const wait = { timeout: 25000 };
  const grid = frame.getByRole('table');
  const tab = (name) => frame.getByRole('tab', { name, exact: true });
  await expect(grid).toContainText('Beach 1', wait);
  await expect(grid).toHaveAttribute('aria-rowcount', '527');
  await expect(grid).toHaveAttribute('aria-colcount', '29');
  await expect(grid.getByRole('rowheader').first()).toHaveText('4');
  await expect(grid.getByRole('row')).not.toHaveCount(527);
  const grip = grid.getByRole('separator', { name: 'Resize column 3', exact: true });
  const width = Number(await grip.getAttribute('aria-valuenow'));
  assert(width > 0);
  await grip.press('ArrowRight');
  await expect(grip).toHaveAttribute('aria-valuenow', String(width + 10));
  await grid.evaluate((g) => g.scrollTo(0, g.scrollHeight));
  await expect(grid).toContainText('Beach 526', wait);
  await expect(grid.getByRole('columnheader').first()).toContainText('Station');
  await expect(grid.getByRole('rowheader').last()).toHaveText('530');
  await grid.evaluate((g) => (g.scrollLeft = g.scrollWidth));
  await expect(grid).toContainText('East 526', wait);
  await expect(grid).not.toContainText('Beach 526');
  await tab('Notas').tap();
  await expect(grid).toContainText('Farol do norte', wait);
  await expect(tab('Notas')).toHaveAttribute('aria-selected', 'true');
  await tab('Notas').press('ArrowLeft');
  await expect(tab('Coast')).toHaveAttribute('aria-selected', 'true');
  await expect(grid).toContainText('Beach 1', wait);
  await expect(grid).not.toContainText('Farol do norte');
}
