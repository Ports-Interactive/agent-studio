// App-server fixture → real native show_artifact handler → store or 1.x relay →
// GPUI → opaque preview. Step gates avoid assuming render or poll timings.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { expect } from '@playwright/test';

export async function artifactRevisions({
  name,
  page,
  state,
  until,
  shot,
  press,
  send,
  saved,
  profile,
  type,
  embeddedClick,
  focused,
}) {
  assert(['desktop', 'chromium', 'webkit'].includes(name));
  assert(existsSync(join(profile, '.studio-qa')));
  const prompt = '[artifact-revisions-' + name + ']';
  const root = join(profile, 'home', 'artifact-revisions-' + name);
  mkdirSync(root);
  const write = (marker) => writeFileSync(join(root, marker), '1', { flag: 'wx' });
  write('ready');
  const find = () => saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === prompt);
  const reply = () => find()?.messages[1];
  const advance = (step) => write('continue-' + step);
  const score = [];
  async function savedRevision(step, id, revision) {
    const file = join(root, 'preview-' + step);
    // Renderer startup and its four independent viewport loads can finish
    // later than relay propagation. Keep the two failures distinguishable.
    await until(() => existsSync(file), 'Host finished preview ' + step, 150000);
    await until(
      () => reply()?.artifacts?.some((a) => a.id === id && a.revision === revision),
      'Saved ' + id + ' revision ' + revision,
      60000,
    );
    score.push(Number(readFileSync(file, 'utf8')));
    assert(!reply().artifacts.some((a) => a.id === 'invalid'));
  }
  const matching = async (pattern) => {
    const item = (f) => Object.keys(f.controls).find((k) => pattern.test(k));
    const frame = await until(item, 'Find ' + pattern);
    await press(item(frame));
  };
  const inner = () =>
    page.frameLocator('[data-studio-surface]:visible > iframe').frameLocator('iframe');
  const shown = async (title, revision, modal) => {
    const frame = await until(
      (s) =>
        s.viewer.document === title &&
        s.viewer.revision === revision &&
        s.viewer.modal === modal &&
        s.viewer.loaded === 1 &&
        s.viewer.visible === 1,
      'Show ' + title + ' at revision ' + revision,
      45000,
    );
    assert.equal(frame.viewer.errors, 0);
    if (page) {
      await expect(page.locator('[data-studio-surface]:visible > iframe')).toHaveAttribute(
        'sandbox',
        'allow-scripts',
      );
      await expect(
        page.frameLocator('[data-studio-surface]:visible > iframe').locator('iframe'),
      ).toHaveAttribute('sandbox', 'allow-scripts');
    }
    return frame.viewer;
  };
  async function hidden() {
    await until(
      (f) => !f.viewer.visible && !f.viewer.modal && !f.viewer.cover,
      'Return to the conversation',
    );
    if (page) await expect(page.locator('[data-studio-surface]:visible > iframe')).toHaveCount(0);
    else await expect.poll(focused).toBe(true);
  }

  try {
    if ((await state()).messages || (await state()).draft)
      await press(page ? 'mobile-new' : 'nav-add');
    await until((f) => !f.messages && !f.draft, 'Fresh conversation');
    await send(prompt);
    await savedRevision(1, 'atlas', 1);
    if (page) {
      await hidden();
      await matching(/^open-page-.*:artifact:atlas$/);
      await shown('Atlas one', 1, true);
      await expect(inner().getByRole('heading')).toHaveText('Atlas one');
      await inner().getByRole('button').tap();
      await expect(inner().getByRole('button')).toHaveText('Active');
    } else {
      const panel = await shown('Atlas one', 1, false);
      assert(panel.automatic);
      assert(await focused(), 'Opening beside a live reply must not steal native focus');
      await shot('artifact-live');
      await press('document-close');
      await hidden();
    }
    advance(1);
    await savedRevision(2, 'atlas', 2);
    if (!page) {
      await hidden();
      await matching(/^open-page-.*:artifact:atlas$/);
    }
    await shown('Atlas two', 2, true);
    if (page) await expect(inner().getByRole('heading')).toHaveText('Atlas two');
    await shot('artifact-replaced');
    advance(2);
    await savedRevision(3, 'atlas', 3);
    await shown('Atlas SVG', 3, true);
    const drawing = reply().artifacts.find((a) => a.id === 'atlas');
    assert.equal(drawing.language, 'svg');
    assert.match(drawing.source, /Atlas · Lima/);
    if (page) {
      await expect(inner().locator('svg text')).toHaveText('Atlas · Lima');
      const download = page.waitForEvent('download');
      await press('document-download');
      const file = await download;
      assert.equal(file.suggestedFilename(), 'Atlas SVG.svg');
      assert.equal(readFileSync(await file.path(), 'utf8'), drawing.source);
    }
    await shot('artifact-drawing');
    await press('document-source');
    await until((f) => f.viewer.source && !f.viewer.visible, 'Source covers only the preview');
    advance(3);
    await savedRevision(4, 'clock', 1);
    const queued = await until(
      (f) => f.viewer.behind === 'Clock one',
      'Queue the next page behind the current reader',
    );
    assert.equal(queued.viewer.document, 'Atlas SVG');
    assert(queued.viewer.source && queued.viewer.modal);
    await press('document-source');
    await shown('Atlas SVG', 3, true);
    await press('document-close');
    if (page) {
      await hidden();
      await matching(/^dock-page-.*:artifact:clock$/);
    }
    const clock = await shown('Clock one', 1, false);
    if (page) {
      assert(clock.cover && !clock.automatic);
      await inner().getByRole('button').tap();
      await expect(inner().getByRole('button')).toHaveText('Active');
    } else {
      const [[x, y]] = clock.frames;
      await embeddedClick(x + 28, y + 17);
    }
    advance(4);
    await savedRevision(5, 'clock', 2);
    await shown('Clock two', 2, false);
    if (page) await expect(inner().getByRole('heading')).toHaveText('Clock two');
    await press('document-close');
    await hidden();
    if (!page) {
      // Type straight into the GPUI composer after child focus and dismissal.
      await type('Keep this draft');
      // The dismissal belongs to this page for the rest of this reply.
      // Deliberately reopen Atlas before leaving its conversation.
      await matching(/^dock-page-.*:artifact:atlas$/);
      await shown('Atlas SVG', 3, false);
      await press('nav-add');
      await until((f) => !f.messages && !f.draft, 'Leave this reply active in its own chat');
    }
    advance(5);
    await savedRevision(6, 'atlas', 4);
    if (!page) {
      assert(!(await state()).viewer.visible);
      await press('open-' + find().id);
      await shown('Atlas four', 4, false);
      assert.equal((await state()).draft, 'Keep this draft'.length);
    } else {
      await hidden();
      await matching(/^open-page-.*:artifact:atlas$/);
      await shown('Atlas four', 4, true);
      await expect(inner().getByRole('heading')).toHaveText('Atlas four');
    }
    advance(6);
    await savedRevision(7, 'clock', 3);
    await until(
      (f) => !f.saving && f.outcome === 'complete' && !f.running,
      'Finish the revision reply',
      45000,
    );
    const current = await shown('Atlas four', 4, !!page);
    assert.equal(current.behind, null, 'Closing Clock applies to that page for this reply');
    assert.equal(current.externalIntents, 0);
    await shot('artifact-returned');
    await press('document-close');
    await hidden();
    const done = reply();
    assert.deepEqual(
      done.artifacts.map((a) => [a.id, a.revision]),
      [
        ['atlas', 4],
        ['clock', 3],
      ],
    );
    await matching(/^open-page-.*:artifact:clock$/);
    await shown('Clock three', 3, true);
    await press('document-close');
    await hidden();
    assert(score.every((v) => v === 0 || v === 4));
    console.log(
      name,
      'passed artifact revisions, unsupported input, modal queue and dismissal. Preview screenshots per step',
      score.join(','),
    );
  } finally {
    write('stop');
    await wait(40);
  }
}
