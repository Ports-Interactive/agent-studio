import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, expect } from '@playwright/test';
import { animated, recordVideo, sample } from './sample-media.mjs';
import { checkRenderedModel } from './model-pixels.mjs';
import { scroller } from './scroll.mjs';
import { preferences } from './preferences.mjs';
import { reachFile } from './visible-file.mjs';

const names = ['Slide.gltf', 'Harbour.webm', 'Morning.wav', 'Evening.wav'];
async function files(profile) {
  assert.equal(readFileSync(join(profile, '.studio-gpui'), 'utf8').trim(), 'agent-studio/2');
  const dir = join(profile, 'home', 'media');
  mkdirSync(dir, { recursive: true });
  const browser = await chromium.launch();
  try {
    const camera = await browser.newPage();
    const shots = [animated(), await camera.evaluate(recordVideo, 22), sample(185), sample(31)];
    shots.forEach((file, i) =>
      writeFileSync(join(dir, names[i]), Buffer.from(file.data, 'base64')),
    );
  } finally {
    await browser.close();
  }
}

export async function media(driver) {
  const { name, state, profile, saved, until, page, type, press, shot, fileButton, embeddedClick } =
    driver;
  const { select, newChat } = preferences(driver);
  await files(profile);
  if ((await state()).messages) await newChat();
  await select('codex');
  const prompt = '[media] ' + name;
  await type(prompt);
  await press('submit');
  const end = await until(
    (s) => s.messages === 2 && !s.running && !s.saving && s.outcome !== 'running',
    'Deliver the silent clips',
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
  }, 'Read the retained metadata');
  const message = chat.messages[1];
  const [group] = message.laterSentFiles;
  assert.deepEqual(
    group.files.map((f) => f.name),
    names,
  );
  assert.deepEqual(
    group.files.map((f) => f.mediaType),
    ['model/gltf+json', 'video/webm', 'audio/wav', 'audio/wav'],
  );
  assert(group.files[2].bytes > 2 * 1024 * 1024);
  const key = (i) => 'open-files-' + message.id + '-tracks-' + i;
  const card = (i) =>
    page.frameLocator('[data-studio-surface]:visible > iframe[title="' + names[i] + '"]');
  const active = (s, i) => s.viewer.cards.find((c) => c.name === names[i] && c.loaded);
  const show = async (i) => {
    await reachFile(driver, key(i));
    const s = await until(
      (s) => !s.viewer.files && active(s, i) && !s.reader.glide,
      'Show ' + names[i],
      35000,
    );
    assert.equal(s.viewer.errors, 0);
    return active(s, i).bounds;
  };
  async function expand(i) {
    await press(key(i));
    const s = await until(
      (s) =>
        s.viewer.files &&
        s.viewer.loaded === 1 &&
        s.viewer.position?.index === i &&
        !s.controls['document-close'],
      'Expand ' + names[i],
      35000,
    );
    assert.equal(s.viewer.errors, 0);
    assert.equal(s.viewer.visible, 1);
    assert.deepEqual(s.viewer.cards, []);
    assert.equal(s.viewer.position.total, 4);
    if (page) await expect(card(i).locator('header strong')).toHaveText(names[i]);
    else await pause(400);
  }
  async function close(i) {
    if (page) await card(i).getByRole('button', { name: 'Close', exact: true }).tap();
    else await fileButton();
    await until(
      (s) =>
        !s.viewer.modal &&
        !s.viewer.files &&
        active(s, i) &&
        s.viewer.visible === s.viewer.cards.length,
      'Return to ' + names[i],
    );
    if (page) await expect(card(i).locator('main.inline')).toBeVisible();
  }
  await show(3);
  const [x, y, w, h] = await show(2);
  const s = await until((s) => active(s, 2) && active(s, 3), 'Two independent sound players');
  assert(s.reader.following && !s.reader.glide);
  await shot('recordings');
  if (!page) {
    await embeddedClick(x + 18, y + h / 2);
    await until((s) => s.viewer.playing === names[2], 'Native WAV playing');
    await pause(650);
    await embeddedClick(x + w * 0.85, y + h / 2);
    await pause(450);
    await shot('seek');
    await expand(2);
    await shot('recording');
    assert.equal((await state()).viewer.playing, names[2]);
    await close(2);
    assert.equal((await state()).viewer.playing, names[2]);
    await shot('after-seek');
  } else {
    const audio = (i) => card(i).locator('audio');
    const play = (i) => card(i).getByRole('button', { name: 'Play', exact: true });
    await expect(audio(2)).not.toHaveAttribute('src', /.+/);
    await expect(audio(3)).not.toHaveAttribute('src', /.+/);
    await play(2).tap();
    if (name === 'webkit') {
      // The Windows port denies Blob playback, including on an empty page.
      // Assert the actual failure path. A build with support must play.
      await expect
        .poll(
          async () =>
            (await audio(2).count()) ? audio(2).evaluate((a) => a.currentTime > 0.02) : true,
          { timeout: 25000 },
        )
        .toBe(true);
    }
    if (name === 'webkit' && (await card(2).getByRole('alert').count())) {
      await expect(card(2).getByRole('alert')).toContainText('Cannot play this audio.');
      await card(2).getByRole('button', { name: 'Retry', exact: true }).tap();
      await expect(play(2)).toBeEnabled();
      console.log(name, 'Playback unavailable, error and recovery only');
    } else {
      await expect
        .poll(() => audio(2).evaluate((a) => a.currentTime), { timeout: 25000 })
        .toBeGreaterThan(0.05);
      await expect(audio(2)).toHaveJSProperty('duration', 185);
      const slider = card(2).getByRole('slider', { name: 'Position' });
      await slider.focus();
      await page.keyboard.press('Space');
      await expect(audio(2)).toHaveJSProperty('paused', true);
      await expect(slider).toHaveAttribute('aria-valuetext', / of 3:05$/);
      await page.keyboard.press('PageUp');
      await expect.poll(() => audio(2).evaluate((a) => a.currentTime)).toBeGreaterThan(18);
      await page.keyboard.press('Space');
      await expect(audio(2)).toHaveJSProperty('paused', false);
      await page.keyboard.press('End');
      await page.keyboard.press('ArrowLeft');
      await expect.poll(() => audio(2).evaluate((a) => a.currentTime)).toBeGreaterThan(170);
      if (await audio(2).evaluate((a) => a.paused)) await play(2).tap();
      await card(2).getByRole('button', { name: 'Mute', exact: true }).tap();
      const id = await audio(2).evaluate((a) => a.src);
      await expand(2);
      await expect(audio(2)).toHaveJSProperty('muted', true);
      await expect(audio(2)).toHaveJSProperty('src', id);
      await expect(audio(2)).toHaveJSProperty('paused', false);
      await shot('recording');
      await close(2);
      await expect(audio(2)).toHaveJSProperty('src', id);
      await expect(audio(2)).toHaveJSProperty('paused', false);
      await play(3).tap();
      await expect(audio(3)).toHaveJSProperty('paused', false);
      await expect(audio(2)).toHaveJSProperty('paused', true);
      assert((await audio(2).evaluate((a) => a.currentTime)) >= 179.9);
      await until(s => s.viewer.playing === names[3], 'Take over playback');
      // A player outside the painted window may keep sounding. Its frame
      // and source must be the same when the card returns.
      // A user gesture starts play() before the remote bytes arrive. Verify
      // actual playback before comparing the URL across a hide / show.
      await expect(audio(3)).toHaveJSProperty('duration', 31, { timeout: 25000 });
      await expect.poll(() => audio(3).evaluate(a => a.currentTime), { timeout: 25000 })
        .toBeGreaterThan(0.05);
      const track = await audio(3).evaluate(a => [a.src, a.currentTime]);
      assert.match(track[0], /^blob:/);
      await expect(audio(3)).toHaveJSProperty('currentSrc', track[0]);
      await expand(2);
      await pause(350);
      assert.equal((await state()).viewer.playing, names[3]);
      await close(2);
      await expect(audio(3)).toHaveJSProperty('src', track[0]);
      await expect.poll(() => audio(3).evaluate(a => a.currentTime)).toBeGreaterThan(track[1]);
      await card(3).getByRole('button', { name: 'Pause' }).tap();
      await until(s => !s.viewer.playing, 'Pause the second recording');
    }
  }
  await show(1);
  if (page) {
    const player = card(1).locator('video');
    await expect(player).not.toHaveAttribute('src', /.+/);
    await card(1).getByRole('button', { name: 'Play', exact: true }).tap();
    if (name === 'chromium') {
      await expect
        .poll(() => player.evaluate((v) => v.currentTime), { timeout: 25000 })
        .toBeGreaterThan(0.1);
      await player.evaluate((v) => v.pause());
      const [src, time] = await player.evaluate((v) => [v.src, v.currentTime]);
      await expand(1);
      await expect(player).toHaveJSProperty('src', src);
      await expect(player).toHaveJSProperty('currentTime', time);
      await shot('movie');
      await close(1);
      await expect(player).toHaveJSProperty('currentTime', time);
    } else {
      await expect
        .poll(
          () => player.count().then((n) => !n || player.evaluate((v) => v.currentTime > 0.02)),
          { timeout: 25000 },
        )
        .toBe(true);
      if (!(await player.count())) {
        await expect(card(1).getByRole('alert')).toContainText('Cannot play this video.');
        await card(1).getByRole('button', { name: 'Retry' }).tap();
        await expect(player).toBeVisible();
      }
    }
  } else {
    await expand(1);
    await shot('movie');
    await close(1);
  }
  // The expand action sits below the model. A visible action alone does
  // not imply the lazy 3D scene has intersected the reader's viewport.
  const margin = scroller(
    {
      ...driver,
      state: async () => {
        const s = await state();
        const [x, y, , height] = s.reader.bounds;
        return { controls: { gutter: [x, y, 52, height] } };
      },
    },
    'gutter',
  );
  if (name === 'chromium') {
    const touch = await page.context().newCDPSession(page);
    const point = (type, x, y) =>
      touch.send('Input.dispatchTouchEvent', {
        type,
        touchPoints: type === 'touchEnd' ? [] : [{ x, y, id: 1 }],
      });
    await point('touchStart', 38, 190);
    for (let i = 1; i <= 14; i++) await point('touchMove', 38, 190 + i * 28);
    await pause(150);
    await point('touchEnd');
    await touch.detach();
    await pause(450);
  } else await margin(-400);
  await show(0);
  // At desktop width the stage can be taller than the entire reading
  // viewport. Position its bottom bar so both actions and scene are visible.
  const reveal = Date.now();
  for (;;) {
    const s = await until((s) => !s.reader.glide && s.reader.height > 0, 'Read the new stage bounds');
    if (active(s, 0)?.bounds[3] > 150) break;
    assert(Date.now() - reveal < 18000, 'Reveal the model using the conversation gutter');
    await margin(-180);
  }
  await until((s) => active(s, 0)?.bounds[3] > 150, 'Expose the actual model stage');
  if (page) {
    const clip = card(0).getByRole('combobox', { name: 'Animation' });
    await expect(card(0).locator('.model-canvas canvas,img.turn').first()).toBeVisible({
      timeout: 45000,
    });
    if (name === 'chromium') {
      await clip.tap({ timeout: 20000 });
      await card(0).getByRole('option', { name: 'Return' }).tap();
      await expect(clip).toHaveText('Return');
      const light = card(0).getByRole('combobox', { name: 'Lighting' });
      await light.tap();
      await card(0).getByRole('option', { name: 'Flat' }).tap();
      await expect(light).toHaveText('Flat');
      await expect.poll(() => page.evaluate(() =>
        localStorage.getItem('agent-studio.model-lighting'))).toBe('flat');
    }
  } else await pause(750);
  await shot('animated-card');
  if (name === 'chromium') {
    const touch = await page.context().newCDPSession(page);
    const stage = await card(0).locator('.model-canvas canvas').boundingBox();
    const before = await state();
    const [, top, , span] = before.reader.bounds;
    const last = Math.min(top + span, stage.y + stage.height) - 8;
    assert(last - Math.max(stage.y, top) > 89);
    const move = (type, delta) => touch.send('Input.dispatchTouchEvent', {
      type,
      touchPoints: type === 'touchEnd' ? [] : [{ x: stage.x + stage.width / 2, y: last - delta, id: 1 }],
    });
    await move('touchStart', 0);
    for (let i = 1; i <= 10; i++) await move('touchMove', i * 8);
    await pause(150);
    await move('touchEnd', 80);
    await touch.detach();
    await pause(400);
    const after = await state();
    const moved = after.feed.position - before.feed.position;
    const expectPixels = Math.min(80, before.feed.max - before.feed.position);
    console.log('Swipe across a moving model frame', moved, 'expected', expectPixels);
    assert(expectPixels > 60 && Math.abs(moved - expectPixels) < 3);
  }
  await show(0);
  await expand(0);
  if (page && name === 'chromium') {
    await expect(card(0).getByRole('combobox', { name: 'Animation' })).toHaveText('Return');
    await expect(card(0).getByRole('combobox', { name: 'Lighting' })).toHaveText('Flat');
  }
  await checkRenderedModel(driver, 'animated');
  await close(0);
  await newChat();
  await until((s) => !s.viewer.visible && !s.viewer.modal, 'Release media frames on chat switch');
  console.log(name, 'Media and model controls exercised with real retained files');
}
