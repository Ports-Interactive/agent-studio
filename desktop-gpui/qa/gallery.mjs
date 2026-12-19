// Desktop and paired mobile clients read the same retained files, independently.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, renameSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { expect } from '@playwright/test';
import { placed } from './position.mjs';
import { preferences } from './preferences.mjs';
import { scroller } from './scroll.mjs';
import { scenery } from './gallery-data.mjs';

const pictures = (s) => s.viewer.pictures;
const ready = (s) => !s.saving && !s.running && s.outcome === 'complete' && !s.reader.glide;
const stable = (s) => {
  const { visible, loaded, errors } = pictures(s);
  return ready(s) && visible > 0 && loaded + errors === visible;
};

export async function gallery(driver) {
  const { name, state, profile, saved, until, input, page, type, press, shot } = driver;
  const { select, newChat } = preferences(driver);
  assert.equal(readFileSync(join(profile, '.studio-gpui'), 'utf8').trim(), 'agent-studio/2');
  const reference = scenery(join(profile, 'home', 'landscapes'));
  const send = async (tag) => {
    if ((await state()).messages) await newChat();
    await select('codex');
    const prompt = '[' + tag + '] ' + name;
    await type(prompt);
    await press('submit');
    await until(
      (s) => s.messages === 2 && !s.running && !s.saving && s.outcome !== 'running',
      'Finish ' + tag,
      45000,
    );
    let message;
    await until(
      () => {
        try {
          message = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === prompt)
            ?.messages[1];
          return message?.status === 'complete';
        } catch (error) {
          if (error.code !== 'ENOENT') throw error;
        }
      },
      'Save the original reply',
      15000,
    );
    return message;
  };
  const first = await send('captions');
  assert.deepEqual(
    first.sentFiles.map((g) => g.caption),
    ['iris', 'peach', 'jade'],
  );
  const trio = await until(
    (s) => stable(s) && pictures(s).loaded === 3,
    'Join three neighbouring file deliveries',
    30000,
  );
  const y = pictures(trio).tiles.map((id) => trio.controls[id][1]);
  assert(Math.max(...y) - Math.min(...y) < 1, 'Captions share a justified row');
  await shot('gallery-captions');
  await newChat();
  const fresh = await until((s) => !pictures(s).visible, 'Release offscreen pictures');
  const before = pictures(fresh).requests;
  const message = await send('gallery');
  const [group] = message.sentFiles;
  assert.deepEqual(
    group.files.map(({ name, width, height, bytes }) => ({ name, width, height, bytes })),
    reference,
  );
  const key = (n) => 'open-files-' + message.id + '-landscapes-' + n;
  const last = reference.length - 1;
  await placed(until, key(last), (s) => stable(s) && pictures(s).loaded > 0);
  const end = pictures(await state());
  console.log(
    name,
    'Visible end',
    end.visible,
    'loaded',
    end.loaded,
    'requests',
    end.requests - before,
  );
  assert.equal(end.errors, 0);
  assert(end.requests - before < last, 'Do not fetch the entire gallery');
  assert(end.tiles.includes(key(last)) && !end.tiles.includes(key(0)));
  await shot('gallery-end');
  // Move just one retained file in this disposable profile. Images that have
  // never appeared must still be able to fail and recover on the first read.
  assert.match(group.runId, /^[a-f0-9-]{36}$/i);
  const run = join(profile, 'tool-output', group.runId);
  const needle = 'image-' + group.files[0].index + '.png';
  const matches = readdirSync(run, { recursive: true }).filter((f) => f.endsWith(needle));
  assert.equal(matches.length, 1);
  const image = join(run, matches[0]);
  const scroll = scroller(
    {
      input,
      page,
      state: async () => ({ controls: { chat: (await state()).reader.bounds } }),
    },
    'chat',
  );
  renameSync(image, image + '.test');
  try {
    let previous = (await state()).feed.position;
    for (let i = 0; i < 80; i++) {
      const frame = await state();
      if (pictures(frame).tiles.includes(key(0)) && frame.feed.position < 1) break;
      await scroll(-Math.max(240, frame.reader.bounds[3] * 0.68));
      const next = (
        await until(
          (s) => s.feed.position < previous || s.feed.position < 1,
          'Scroll to an earlier row',
          3000,
        )
      ).feed.position;
      previous = next;
    }
    const failure = await until(
      (s) => stable(s) && s.controls['retry-' + key(0)],
      'Report the failed retained read',
      30000,
    );
    assert.equal(pictures(failure).errors, 1);
    assert(!pictures(failure).tiles.includes(key(last)));
    await shot('gallery-missing');
  } finally {
    renameSync(image + '.test', image);
  }
  await placed(until, 'retry-' + key(0));
  await press('retry-' + key(0));
  const restored = await until(
    (s) => stable(s) && !pictures(s).errors && pictures(s).tiles.includes(key(0)),
    'Recover the original image',
    30000,
  );
  assert.equal(pictures(restored).visible, pictures(restored).loaded);
  await pause(260);
  await shot('gallery-first');
  await placed(until, key(0));
  await press(key(0));
  const enlarged = await until(
    (s) => s.viewer.modal && s.viewer.files && s.viewer.loaded,
    'Open an original image',
    25000,
  );
  assert.equal(enlarged.viewer.errors, 0);
  if (page) {
    const frame = page.frameLocator('[data-studio-surface]:visible > iframe');
    const picture = frame.locator('img.picture');
    const original = async (i) => {
      await expect(frame.locator('header strong')).toHaveText(reference[i].name);
      await expect
        .poll(() => picture.evaluate((im) => [im.naturalWidth, im.naturalHeight]), {
          timeout: 15000,
        })
        .toEqual([reference[i].width, reference[i].height]);
    };
    await original(0);
    await frame.getByRole('button', { name: 'Next file' }).tap();
    await original(1);
    await frame.getByRole('button', { name: 'Previous file' }).tap();
    await original(0);
    await shot('gallery-enlarged');
    await frame.getByRole('button', { name: 'Close', exact: true }).tap();
  } else {
    await pause(400);
    await shot('gallery-enlarged');
    input('escape');
  }
  await until(
    (s) => !s.viewer.modal && stable(s) && pictures(s).tiles.includes(key(0)),
    'Restore gallery and reading position',
  );
  await newChat();
  await until((s) => !pictures(s).visible && !pictures(s).loaded, 'Release gallery');
  console.log(
    name,
    'Group captions, retained image dimensions, viewport reads, missing bytes, retry and full viewer passed',
  );
}
