// Part of the paired isolated native host / relay / phone journey. These checks
// drive the outer GPUI controls and inspect the actual inner document separately.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { expect } from '@playwright/test';
import { checkTinyImage, reachFile, screenCard } from './visible-file.mjs';

export async function content({ page, state, screen, until, button, type }) {
  const frame = () => page.frameLocator('[data-studio-surface]:visible > iframe');
  const inner = () => frame().frameLocator('iframe');
  const matching = async (pattern) => {
    const find = (s) => Object.keys(s.controls).find((name) => pattern.test(name));
    const current = await until(find, 'Find ' + pattern);
    await button(find(current));
  };
  const loaded = async (modal = true) => {
    const f = await until(
      (s) => (s.viewer?.loaded && s.viewer.modal === modal) || s.viewer?.errors,
      'Place content in a visible browser frame',
      25000,
    );
    assert.equal(f.viewer.errors, 0);
    assert.equal(f.viewer.visible, 1);
    await expect(page.locator('[data-studio-surface]:visible > iframe')).toHaveAttribute(
      'sandbox',
      'allow-scripts',
    );
  };
  const close = async () => {
    if ((await state()).viewer.files)
      await frame().getByRole('button', { name: 'Close', exact: true }).tap();
    else await button('document-close');
    const s = await until((s) => !s.viewer.modal && !s.viewer.files && !s.viewer.cover &&
      s.viewer.visible === s.viewer.cards.length, 'Only inline cards remain after closing the viewer');
    await expect(page.locator('[data-studio-surface]:visible > iframe')).toHaveCount(s.viewer.cards.length);
    if (s.viewer.cards.length) await expect(frame().locator('main.inline')).toBeVisible();
  };
  const send = async (name) => {
    if ((await state()).messages || (await state()).draft) await button('mobile-new');
    await until((s) => !s.messages && !s.draft && !s.viewer.visible, 'Start a new phone chat');
    await type('[' + name + ']');
    await button('submit');
    const f = await until(
      (s) => !s.saving && s.messages === 2 && s.outcome !== 'running',
      'Remote ' + name,
      45000,
    );
    assert.equal(f.outcome, 'complete');
    assert(!f.viewer.modal && !f.viewer.cover, 'Never automatically cover a phone chat');
  };
  await send('artifact');
  await screen('page-card');
  await matching(/^open-page-/);
  await loaded();
  await expect(frame().locator('iframe')).toHaveAttribute('sandbox', 'allow-scripts');
  await expect(inner().locator('#sample')).toHaveText('Portugal');
  await inner().getByRole('button', { name: 'Next place' }).tap();
  await expect(inner().locator('#sample')).toHaveText('Brasil');
  await screen('page-preview');
  const download = page.waitForEvent('download', { timeout: 12000 });
  await button('document-download');
  const result = await download;
  assert.equal(result.suggestedFilename(), 'Atlas.html');
  const original = readFileSync(await result.path(), 'utf8');
  assert.match(original, /<title>Atlas<\/title>/);
  await expect(page.getByRole('status', { name: 'Download started.' })).toBeVisible();
  await button('document-source');
  await until(
    (s) => s.viewer.source && s.viewer.sourceView?.rows && !s.viewer.visible,
    'Show source without mounted preview on top',
  );
  await screen('page-code');
  // Deny the initial request immediately, then accept the retry. Both
  // writes must use the complete document, independent of preview state.
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        attempts: [],
        async writeText(text) {
          this.attempts.push(text);
          if (this.attempts.length === 1) throw new DOMException('Denied', 'NotAllowedError');
          if (this.attempts.length === 3) return new Promise((_, reject) => {
            this.deny = () => reject(new DOMException('Late failure', 'NotAllowedError'));
          });
        },
      },
    });
  });
  try {
    const feedback = (name) => page.getByRole('status', { name, exact: true });
    const baseline = (await state()).controls['document-copy'];
    const verifyHeader = async (message) => {
      const rect = await feedback(message).boundingBox();
      const current = (await state()).controls;
      assert.deepEqual(current['document-copy'], baseline, 'Feedback must leave Copy in place');
      assert(rect && rect.width > 0 && rect.height > 0);
      assert(
        rect.x + rect.width <= current['document-mode'][0] + 1,
        'The document title and its status stay clear of all header buttons',
      );
      for (const action of ['preview','source','reload','copy','download'])
        assert(rect.y + rect.height <= current['document-' + action][1] + 1,
          'The title and its status stay clear of the entire action row: ' + action);
    };
    await button('document-copy');
    await expect(feedback('Could not copy source.')).toBeVisible();
    await verifyHeader('Could not copy source.');
    await screen('page-copy-denied');
    await button('document-copy');
    await expect(feedback('Copied')).toBeVisible();
    assert.deepEqual(await page.evaluate(() => navigator.clipboard.attempts), [original, original]);
    await verifyHeader('Copied');
    await screen('page-copy-retried');
    await expect(feedback('Copied')).toHaveCount(0);
    // Resolve a previous attempt after a successful retry. Both status
    // announcements and their expiry must follow the most recent action.
    await button('document-copy');
    await button('document-copy');
    await expect(feedback('Copied')).toBeVisible();
    await page.evaluate(() => navigator.clipboard.deny());
    await page.evaluate(() => new Promise((resolve) =>
      requestAnimationFrame(() => requestAnimationFrame(() => resolve(true))),
    ));
    await expect(feedback('Could not copy source.')).toHaveCount(0);
    await expect(feedback('Copied')).toBeVisible();
    await expect(feedback('Copied')).toHaveCount(0);
    await expect(feedback('Could not copy source.')).toHaveCount(0);
  } finally {
    await page.evaluate(() => { delete navigator.clipboard; });
  }
  await button('document-preview');
  await loaded();
  await expect(inner().locator('#sample')).toHaveText('Brasil');
  await button('document-mode');
  await until(
    (s) => s.viewer.cover && !s.viewer.modal && s.viewer.docked,
    'Switch to narrow panel',
  );
  await expect(inner().locator('#sample')).toHaveText('Brasil');
  await button('document-reload');
  await expect(inner().locator('#sample')).toHaveText('Portugal');
  await close();

  await send('visual');
  await loaded(false);
  await expect(inner().locator('p')).toHaveText('Indigo');
  await inner().getByRole('button', { name: 'Next color' }).tap();
  await expect(inner().locator('p')).toHaveText('Lime');
  await screen('visual-inline');
  await matching(/^visual-expand-/);
  await loaded();
  await expect(inner().locator('p')).toHaveText('Lime');
  await button('document-source');
  await until(s => s.viewer.source && s.viewer.sourceView?.rows && !s.viewer.visible, 'Open literal visualization source');
  await button('document-preview');
  await loaded();
  await expect(inner().locator('p')).toHaveText('Lime');
  await button('document-close');
  await loaded(false);
  await expect(inner().locator('p')).toHaveText('Lime');

  await send('files');
  await screen('sent-files');
  for (let i = 0; i < 4; i++) {
    const target = await reachFile({ page, until }, new RegExp('^open-files-.*-' + i + '$'));
    if (i === 0) checkTinyImage(await page.screenshot({ scale: 'css' }), await state(), target);
    if (i === 2) await screen('sent-table-preview');
    await button(target);
    await loaded();
    switch (i) {
      case 0:
        await expect(frame().locator('img.picture')).toBeVisible({ timeout: 15000 });
        break;
      case 1:
        await expect(frame().getByRole('heading', { name: 'Places' })).toBeVisible({
          timeout: 15000,
        });
        break;
      case 2:
        await expect(frame().getByRole('table')).toContainText('Recife', { timeout: 15000 });
        break;
      case 3:
        await expect(frame().locator('.model-canvas canvas,img.turn').first()).toBeVisible({
          timeout: 35000,
        });
        break;
    }
    await screen('sent-' + i);
    await close();
  }
  await send('compare');
  await loaded(false);
  const card = () => frame().locator('main.inline');
  await expect(card().locator('img.picture')).toHaveCount(2, { timeout: 20000 });
  await expect(card().getByRole('radio',{name:'Synced'})).toBeChecked();
  await screen('compare-card');
  await card().locator('.surface-image').first().tap();
  await loaded();
  await expect(frame().locator('img.picture')).toHaveCount(2, { timeout: 20000 });
  await frame().getByRole('button', { name: 'Zoom in', exact: true }).tap();
  await frame().getByRole('radio', { name: 'Free' }).tap();
  await screen('compare-images');
  await close();
  await loaded(false);
  await expect(card().getByRole('radio',{name:'Free'})).toBeChecked();
  await expect(card().locator('.surface-image.zoomed')).toHaveCount(2);
  await card().getByRole('button', {name:'Reset views'}).tap();
  await expect(card().locator('.surface-image.zoomed')).toHaveCount(0);
  await card().locator('.surface-image').first().focus();
  await page.keyboard.press('Enter');
  await loaded();
  await expect(frame().getByRole('radio',{name:'Free'})).toBeChecked();
  await close();
  await send('models');
  await loaded(false);
  await expect(card().locator('.model-canvas canvas,img.turn')).toHaveCount(2, { timeout: 45000 });
  await screen('models-card');
  await card().getByRole('button', { name: 'Expand comparison' }).tap();
  await loaded();
  await expect(frame().locator('.model-canvas canvas,img.turn')).toHaveCount(2, { timeout: 45000 });
  await screen('compare-models');
  await close();

  await send('screen');
  await matching(screenCard);
  await loaded();
  await inner().getByRole('button', { name: 'Read count' }).tap({ timeout: 18000 });
  await expect(inner().locator('output')).toHaveText('3', { timeout: 25000 });
  await screen('saved-screen');
  await close();
  console.log('Paired GPUI documents, comparison and host screen action passed');
}
