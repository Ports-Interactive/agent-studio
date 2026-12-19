import assert from 'node:assert/strict';
import { screenCard } from './visible-file.mjs';
import { expect } from '@playwright/test';

export async function screens({ name, page, press, until, shot, state, send, hide }) {
  const mobile = !!page;
  const nav = async () => {
    if (mobile) await press('open-nav');
    await press('Screens');
    await until(
      (s) => s.screens?.count === 1 && !s.screens.loading && s.controls['screen-row-0'],
      'List the single screen',
    );
  };
  const row = async (kind) => (await state()).screens.rows.findIndex((r) => r.kind === kind);
  const loaded = async () => {
    await until(
      (s) =>
        s.viewer?.modal &&
        s.viewer.loaded &&
        !s.viewer.errors &&
        s.controls['screen-jobs'] &&
        !s.drawer,
      'Saved page shown',
    );
  };
  if (!mobile) {
    await send('[screen]');
    await until(
      (s) => !s.saving && !s.running && s.outcome === 'complete',
      'Save on the test host',
    );
    await press(screenCard);
    await loaded();
    await press('document-close');
    await hide();
    await press('nav-add');
    await until((s) => !s.messages, 'Leave source chat');
  }
  await nav();
  const index = await row('screen');
  assert(index >= 3);
  assert.equal((await state()).screens.groups, 2);
  const group = 'screen-row-' + (await row('group'));
  await press(group);
  await until((s) => !s.screens.rows.some((r) => r.kind === 'screen'), 'Collapse group');
  await press(group);
  await until((s) => s.screens.rows[index]?.kind === 'screen', 'Expand group');
  await shot('screen-library');
  await press('screen-row-' + index);
  await loaded();
  const document =
    mobile && page.frameLocator('[data-studio-surface]:visible > iframe').frameLocator('iframe');
  if (mobile) {
    await document.getByRole('button', { name: 'Read count' }).tap();
    await expect(document.locator('output')).toHaveText('3', { timeout: 25000 });
    await expect
      .poll(() => document.locator('output').evaluate(() => window.studio.values.total), {
        timeout: 25000,
      })
      .toBe(3);
    // Run inside the genuine sandbox. Only return short leaves across
    // Playwright, whose protocol cannot represent the whole tree.
    const checks = await document.locator('output').evaluate(
      async () => {
        const { studio } = window;
        const read = (value) => {
          for (let i = 0; i < 512; i++) {
            if (!Array.isArray(value) || value.length !== 1) return null;
            value = value[0];
          }
          return value?.city;
        };
        const initial = read(studio.values.itinerary);
        // These values fit a standalone JSON decoder, but its job and
        // host envelopes add enough depth to overflow a nested decoder.
        const boundary = [];
        for (const depth of [124, 126, 127, 129]) {
          let point = depth;
          for (let i = 0; i < depth; i++) point = [point];
          await studio.save('boundary', point);
          let back = await studio.load('boundary');
          for (let i = 0; i < depth; i++) back = back[0];
          boundary.push(back);
        }
        await studio.save('boundary', null);
        let itinerary = { city: 'Salvador' };
        for (let i = 0; i < 512; i++) itinerary = [itinerary];
        await studio.save('itinerary', itinerary);
        const current = read(await studio.load('itinerary'));
        const cycle = {};
        cycle.again = cycle;
        const rejected = await studio.save('itinerary', cycle).then(
          () => false,
          (cause) => cause.message === 'This value cannot be saved as JSON.',
        );
        const intact = read(studio.values.itinerary);
        await studio.save('countCopy', 3);
        const count = await studio.load('countCopy');
        await studio.save('countCopy', null);
        const removed = await studio.load('countCopy');
        const retained = read(await studio.load('itinerary'));
        return { initial, current, retained, count, removed, boundary, rejected, intact };
      },
      undefined,
      { timeout: 90000 },
    );
    assert.deepEqual(checks.boundary, [124, 126, 127, 129]);
    assert.equal(checks.current, 'Salvador');
    assert.equal(checks.retained, 'Salvador');
    assert.equal(checks.rejected, true);
    assert.equal(checks.intact, 'Salvador');
    assert.equal(checks.count, 3);
    assert.equal(checks.removed, null);
    if (name === 'webkit' && !process.env.STUDIO_TEST_WEB)
      assert.equal(checks.initial, 'Salvador', 'Another phone must reopen all saved levels');
    // studio.json's completed call disappears once read. Request a
    // retained job independently so the screen can reconnect to its log.
    await document.getByRole('button', { name: 'Keep job' }).tap();
    await expect(document.getByRole('button', { name: 'Kept' })).toBeVisible({ timeout: 25000 });
  }
  await shot('screen-view');
  await press('screen-jobs');
  await until(
    (s) =>
      s.screens.dialog === 'jobs' &&
      !s.screens.busy &&
      s.screens.jobs >= (mobile ? 1 : 0) &&
      !s.viewer.visible,
    'List screen jobs',
  );
  if (mobile) {
    await expect(page.locator('[data-studio-surface]:visible')).toHaveCount(0);
    await until((s) => s.screens.output > 0 && s.screens.running === 0, 'Read retained output');
  }
  await shot('screen-jobs');
  await press('screen-close-dialog');
  await loaded();
  if (mobile) await expect(document.locator('output')).toHaveText('3');
  await press('remove-screen');
  await until(
    (s) => s.screens.dialog === 'delete' && s.controls['screen-cancel'],
    'Confirm deletion',
  );
  await press('screen-cancel');
  await loaded();
  await press('screen-chat');
  await until(
    (s) => s.messages === 2 && !s.viewer.visible && !s.viewer.modal && !s.drawer,
    'Select original chat',
  );
  if (!mobile) await hide();
  await nav();
  await press('screen-row-' + index);
  await loaded();
  if (mobile) await expect(document.locator('output')).toHaveText('3');
  if (mobile && (name === 'webkit' || process.env.STUDIO_TEST_WEB === name)) {
    await press('remove-screen');
    await until(
      (s) => s.screens.dialog === 'delete' && s.controls['screen-delete'],
      'Request removal',
    );
    await press('screen-delete');
    await until(
      (s) => !s.screens.dialog && !s.screens.busy && !s.screens.count && !s.viewer.modal,
      'Removed on host',
    );
  } else {
    await press('document-close');
    if (!mobile) await hide();
  }
  console.log(name || 'Windows', 'Screen groups, jobs, cancellation, source, page reuse passed');
}
