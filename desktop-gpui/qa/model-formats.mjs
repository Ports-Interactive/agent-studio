import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect } from '@playwright/test';
import { checkRenderedModel } from './model-pixels.mjs';
import { models } from './sample-models.mjs';
import { reachFile } from './visible-file.mjs';
import { preferences } from './preferences.mjs';

export async function modelFormats(driver) {
  const { profile, name, saved, until, type, press, state, page, fileButton } = driver;
  const { select, newChat } = preferences(driver);
  const files = models();
  assert.equal(readFileSync(join(profile, '.studio-gpui'), 'utf8').trim(), 'agent-studio/2');
  const dir = join(profile, 'home', 'models');
  mkdirSync(dir, { recursive: true });
  for (const f of files) writeFileSync(join(dir, f.name), f.data);
  if ((await state()).messages) await newChat();
  await select('codex');
  const prompt = '[model-formats] ' + name;
  await type(prompt);
  await press('submit');
  const end = await until(
    (s) => s.messages === 2 && !s.running && !s.saving && s.outcome !== 'running',
    'Receive models',
    45000,
  );
  assert.equal(end.outcome, 'complete');
  let reply;
  await until(() => {
    try {
      reply = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === prompt)?.messages[1];
      return reply?.status === 'complete';
    } catch (e) {
      if (e.code !== 'ENOENT') throw e;
    }
  }, 'Persist model metadata');
  // Model-only batches are readable by 1.x, unlike the audio batch in media.mjs.
  const [group] = reply.sentFiles;
  assert.deepEqual(
    group.files.map((f) => [f.name, f.mediaType, f.bytes]),
    files.map((f) => [f.name, f.type, f.data.length]),
  );
  const last = files.length - 1;
  const key = 'open-files-' + reply.id + '-meshes-' + last;
  await reachFile(driver, key);
  await press(key);
  for (let i = last; i >= 0; i--) {
    const file = files[i];
    const frame = await until(
      (s) =>
        s.viewer.files &&
        s.viewer.loaded === 1 &&
        s.viewer.position?.index === i &&
        !s.controls['document-close'],
      'Expand ' + file.name,
      45000,
    );
    assert.equal(frame.viewer.errors, 0);
    assert.equal(frame.viewer.visible, 1);
    assert.equal(frame.viewer.position.total, files.length);
    const card = page?.frameLocator(
      '[data-studio-surface]:visible > iframe[title="' + file.name + '"]',
    );
    if (page) {
      await expect(card.locator('header strong')).toHaveText(file.name);
      const surface = card.locator('.model-canvas canvas,img.turn').first();
      await expect(surface).toBeVisible({ timeout: 45000 });
      console.log(name, file.name, await surface.evaluate((n) => n.tagName));
    }
    await checkRenderedModel(driver, 'pyramid-' + file.name.split('.')[1], i === 0);
    const action = i === 0 ? 'Close' : 'Previous';
    if (page)
      await card
        .getByRole('button', { name: i === 0 ? 'Close' : 'Previous file', exact: true })
        .tap();
    else await fileButton(action);
  }
  await until((s) => !s.viewer.modal && !s.viewer.files, 'Dismiss pyramid');
  await newChat();
  await until((s) => !s.viewer.visible && !s.viewer.modal, 'Release model frames on chat switch');
  console.log(name, 'GLB texture and STL and FBX meshes painted');
}
