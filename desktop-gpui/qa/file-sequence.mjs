import assert from 'node:assert/strict';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { expect } from '@playwright/test';
import { reachFile } from './visible-file.mjs';
import { preferences } from './preferences.mjs';
import { scenery } from './gallery-data.mjs';

export async function sequence(driver) {
  const { name, state, profile, until, page, type, press, shot, fileButton, saved } = driver;
  const { select, newChat } = preferences(driver);
  if ((await state()).messages) await newChat();
  await select('codex');
  const tag = '[captions] sequence ' + name;
  scenery(join(profile, 'home', 'landscapes'), 3);
  for (const [n, prompt] of [tag, '[compare] sequence', '[files] sequence'].entries()) {
    await type(prompt);
    await press('submit');
    const s = await until(
      (s) => s.messages === 2 * (n + 1) && !s.running && !s.saving && s.outcome !== 'running',
      'Complete group ' + n,
      45000,
    );
    assert.equal(s.outcome, 'complete');
    if (n === 0)
      await until(
        s => s.reader.following && !s.reader.glide && s.feed.tail && s.viewer.pictures.loaded === 3,
        'Loading all three pictures during send must preserve end following',
        25000,
      );
  }
  let reply;
  await until(() => {
    try {
      reply = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === tag)?.messages[5];
      return reply?.status === 'complete';
    } catch (error) {
      if (error.code !== 'ENOENT') throw error;
    }
  }, 'Save the final delivery', 15000);
  const id = 'open-files-' + reply.id + '-sample-1';
  await until(
    (s) =>
      s.reader.following && !s.reader.glide && s.feed.tail &&
      (s.viewer.pictures.loaded > 0 || s.viewer.previews.loaded > 0 ||
        (!s.viewer.pictures.visible && !s.viewer.previews.visible &&
          s.viewer.cards.some(card=>card.loaded && card.name==='Sail.obj'))),
    'Resolving visible files during send must preserve end following',
  );
  await reachFile(driver, id);
  await press(id);
  const names = [
    'View 00.png',
    'View 01.png',
    'View 02.png',
    null,
    'One.png',
    'Summary.md',
    'Cities.csv',
    'Sail.obj',
  ];
  const frame = () => page.frameLocator('[data-studio-surface]:visible > iframe');
  const at = async (index) => {
    const s = await until(
      (s) =>
        s.viewer.files &&
        s.viewer.loaded &&
        !s.controls['document-close'] &&
        s.viewer.position?.index === index,
      'Select position ' + (index + 1),
      25000,
    );
    assert.equal(s.viewer.errors, 0);
    assert.deepEqual(s.viewer.position, { index, total: names.length, comparison: index === 3 });
    if (!page) {
      // The probe sees a placement before WebView2 is ready to receive the next click.
      await pause(320);
      return;
    }
    await expect(frame().locator('header .position')).toContainText(
      index + 1 + ' of ' + names.length,
    );
    if (names[index]) await expect(frame().locator('header strong')).toHaveText(names[index]);
    if (index === 3)
      await expect(frame().locator('img.picture')).toHaveCount(2, { timeout: 20000 });
    else if (index < 5) {
      await expect(frame().locator('img.picture')).toHaveAttribute('alt', names[index]);
      await expect(frame().locator('img.picture')).toBeVisible();
    } else if (index === 5)
      await expect(frame().getByRole('heading', { name: 'Places' })).toBeVisible({
        timeout: 20000,
      });
    else if (index === 6)
      await expect(frame().getByRole('table')).toContainText('Recife', { timeout: 20000 });
    else
      await expect(frame().locator('.model-canvas canvas,img.turn').first()).toBeVisible({
        timeout: 35000,
      });
    await expect(frame().getByRole('button', { name: 'Previous file' })).toBeEnabled({
      enabled: index > 0,
    });
    await expect(frame().getByRole('button', { name: 'Next file' })).toBeEnabled({
      enabled: index < names.length - 1,
    });
  };
  async function action(key) {
    if (page)
      await frame()
        .getByRole('button', { name: key === 'Close' ? key : key + ' file', exact: true })
        .tap();
    else await fileButton(key);
  }
  await at(5);
  for (let index = 4; index >= 0; index--) {
    await action('Previous');
    await at(index);
    if (index === 3) await shot('sequence-comparison');
  }
  await shot('sequence-first');
  for (let index = 1; index < names.length; index++) {
    if (page && index === 1) {
      const pane = frame().locator('.stage');
      const box = await pane.boundingBox();
      const x = box.x + box.width * 0.75;
      const y = box.y + box.height / 2;
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x - box.width * 0.55, y, { steps: 9 });
      await page.mouse.up();
    } else if (page && index === 2) {
      await frame().getByRole('button', { name: 'Next file' }).focus();
      await page.keyboard.press('ArrowRight');
    } else await action('Next');
    await at(index);
  }
  await shot('sequence-last');
  await action('Close');
  await until(
    (s) => !s.viewer.modal && !s.viewer.files &&
      s.viewer.visible === s.viewer.cards.length && s.controls[id],
    'Close the whole conversation viewer',
  );
  await newChat();
  console.log(
    name,
    'Eight positions in five groups across three replies passed in both directions',
  );
}
