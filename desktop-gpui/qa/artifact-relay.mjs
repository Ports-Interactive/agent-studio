// Use a separate loopback device for actual saved-page changes while the
// reader has a preview open. The browser intent counter replaces OS handoff
// in GPUI test mode. The native QA profile independently refuses claude.ai.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { expect } from '@playwright/test';
import { testDevice } from '../relay-client/tests/fixture.mjs';
import { selectSource } from './artifact-selection.mjs';
import { trackSourceWorker } from './artifact-worker.mjs';

async function eventually(read, description) {
  const end = Date.now() + 30000;
  do {
    const result = await read();
    if (result) return result;
    await wait(120);
  } while (Date.now() < end);
  throw Error(description);
}

export async function relayArtifacts({
  name,
  page,
  relay,
  profile,
  state,
  press,
  shot,
  until,
  input,
}) {
  assert(existsSync(join(profile, '.studio-qa')));
  assert(!existsSync(join(profile, '.studio-native')));
  assert.equal((await state()).viewer.externalIntents, 0);
  const external = [];
  if (page) {
    page.context().on('page', () => external.push('tab'));
    await page.context().route(/^https?:\/\/[^/]*claude\.ai\//, (route) => {
      external.push('request');
      return route.abort();
    });
  }
  const { call } = testDevice(relay);
  const connection = await eventually(async () => {
    const { revision } = await call('v1/state/revision');
    if (!revision) return;
    const { meta } = await call('v1/state/meta');
    const owner = meta.fleet?.accounts?.find((account) => account.provider === 'claude');
    return meta.fleet?.connections?.find((c) => c.accountId === owner?.id);
  }, 'Find the synthetic Claude account');
  const settings = {
    connectionId: connection.id,
    provider: 'claude',
    model: 'opus',
    reasoning: 'high',
    instructions: '',
  };
  const now = () => new Date().toISOString();
  const createdAt = now();
  const hosted = {
    id: randomUUID(),
    title: 'Field notes',
    revision: 7,
    url: 'https://claude.ai/artifact/123456789ABCDEFGHJKLMN',
  };
  const local = (n) => ({
    id: 'guide',
    title: 'Chart ' + n,
    revision: n,
    language: 'html',
    source:
      '<!doctype html><title>Chart</title><h1>Survey ' +
      n +
      '</h1><button onclick="this.textContent=4">3</button>',
  });
  const user = (text) => ({
    id: randomUUID(),
    role: 'user',
    createdAt,
    status: 'complete',
    blocks: [{ type: 'markdown', text }],
  });
  const assistant = (values) => ({
    id: randomUUID(),
    runId: randomUUID(),
    role: 'assistant',
    createdAt,
    status: 'complete',
    settings,
    blocks: [{ type: 'markdown', text: 'Read the field notes.' }],
    ...values,
  });
  const first = assistant({ artifacts: [local(1)], publishedArtifacts: [hosted] });
  const chat = {
    id: randomUUID(),
    title: 'Field notes ' + name,
    titleStatus: 'generated',
    settings,
    archived: false,
    createdAt,
    updatedAt: createdAt,
    messages: [user('Show the diagram.'), first],
  };
  async function patch() {
    chat.updatedAt = now();
    await eventually(async () => {
      const { revision } = await call('v1/state/revision');
      const receipt = await call('v1/state/patch', { revision, upsert: [chat] });
      return !receipt.conflict;
    }, 'Patch the selected conversation over the private relay');
  }
  await patch();
  if (page) await press('open-nav');
  await until((s) => s.controls['open-' + chat.id], 'Find the synthetic saved conversation');
  await press('open-' + chat.id);
  const hostedCard =
    'open-page-' + first.id + ':published:' + connection.accountId + ':' + hosted.id;
  const firstCard = 'open-page-' + first.id + ':artifact:guide';
  const ready = await until(
    (s) => s.messages === 2 && !s.drawer && s.controls[hostedCard] && s.controls[firstCard],
    'Hydrate hosted and local cards',
  );
  assert(
    !ready.viewer.modal && !ready.viewer.docked && !ready.viewer.visible,
    'A checkpoint alone must not open a page',
  );
  await shot('artifact-checkpoint');
  await press(firstCard);
  await until(
    (s) => s.viewer.document === 'Chart 1' && s.viewer.modal && s.viewer.loaded === 1,
    'Load revision one',
  );
  const heading = () =>
    page
      .frameLocator('[data-studio-surface]:visible > iframe')
      .frameLocator('iframe')
      .getByRole('heading');
  if (page) await expect(heading()).toHaveText('Survey 1');
  first.artifacts = [local(3)];
  await patch();
  await until(
    (s) => s.viewer.document === 'Chart 3' && s.viewer.revision === 3 && s.viewer.loaded === 1,
    'Refresh an active page after a poll',
    45000,
  );
  if (page) await expect(heading()).toHaveText('Survey 3');
  await shot('artifact-synced');
  const workers = page ? await trackSourceWorker(page) : null;
  await press('document-source');
  const small = await until((s) => s.viewer.sourceView?.rows === 1, 'Read one-line source');
  assert.equal(small.viewer.sourceView.worker, false);
  await workers?.small();
  const expanded = (revision) => {
    const row = local(revision);
    const lines = Array.from(
      { length: 4096 + revision },
      (_, i) => 'Survey ' + i + ' · Lima / 東京',
    );
    const markers = ['  Start of range', '', '    ', '\tLima\t東京 · 🌐', 'End of range  '].join(
      '\r\n',
    );
    row.source += ['', '<!--', '漢字'.repeat(88), 'W'.repeat(410), markers, ...lines, '-->'].join(
      '\n',
    );
    return row;
  };
  const sourceFrame = async (revision) => {
    const row = first.artifacts[0];
    return until(
      (s) =>
        s.viewer.document === row.title &&
        s.viewer.revision === revision &&
        s.viewer.source &&
        s.viewer.sourceView?.rows === row.source.split('\n').length &&
        s.viewer.sourceView.maxX > 500 &&
        s.viewer.sourceView.maxY > 10000,
      'Size and scroll the large revision ' + revision,
      45000,
    );
  };
  first.artifacts = [expanded(4)];
  await patch();
  await workers?.cancel(press, until);
  const long = await sourceFrame(4);
  assert.equal(long.viewer.sourceView.worker, !!page);
  await workers?.done(2);
  const x = long.width / 2,
    y = long.height * 0.56;
  assert.equal(long.viewer.bytes, Buffer.byteLength(first.artifacts[0].source));
  async function wheel(dx, dy) {
    if (!page) return input('wheel', x, y, -2400);
    await page.mouse.move(x, y);
    if (name === 'chromium') return page.mouse.wheel(dx, dy);
    await page.evaluate(
      ({ x, y, dx, dy }) => {
        document.elementFromPoint(x, y).dispatchEvent(
          new WheelEvent('wheel', {
            clientX: x,
            clientY: y,
            deltaX: dx,
            deltaY: dy,
            bubbles: true,
            cancelable: true,
          }),
        );
      },
      { x, y, dx, dy },
    );
  }
  if (page) {
    await wheel(1000, 0);
    await until((s) => s.viewer.sourceView?.x > 0, 'Scroll to the end of a wide source row');
    await wheel(-2500, 0);
    await until((s) => s.viewer.sourceView?.x === 0, 'Return to line offsets');
    await selectSource({ page, source: first.artifacts[0].source, until, wheel, shot });
  }
  await wheel(0, 1200);
  const scrolled = await until(
    (s) => s.viewer.sourceView?.y > 0 && s.viewer.sourceView.y < s.viewer.sourceView.maxY,
    'Move into a long multiline comment',
  );
  const place = scrolled.viewer.sourceView.y;
  await shot('artifact-long-source');
  await press('document-preview');
  await until(
    (s) => !s.viewer.source && s.viewer.loaded === 1 && s.viewer.visible,
    'Return to the revised document',
  );
  if (page) await expect(heading()).toHaveText('Survey 4');
  await press('document-source');
  const again = await sourceFrame(4);
  await workers?.done(2);
  assert(
    Math.abs(again.viewer.sourceView.y - place) <= 1,
    'Keep the source reading position across tabs',
  );
  first.artifacts = [expanded(5)];
  await patch();
  const revised = await sourceFrame(5);
  assert.equal(revised.viewer.sourceView.worker, !!page);
  await workers?.done(3);
  assert(
    Math.abs(revised.viewer.sourceView.y - place) <= 1,
    'Keep the reading position on a live update',
  );
  assert.equal(revised.viewer.bytes, Buffer.byteLength(first.artifacts[0].source));
  await press('document-preview');
  await until(
    (s) => !s.viewer.source && s.viewer.loaded === 1 && s.viewer.visible,
    'Preview the latest revision',
  );
  if (page) {
    await expect(heading()).toHaveText('Survey 5');
    // A stale worker's incompatible header must preserve a readable source
    // with its original position using the same local Rust implementation.
    await workers.stale();
    first.artifacts = [expanded(6)];
    await patch();
    await expect(heading()).toHaveText('Survey 6', { timeout: 45000 });
    await workers.done(3);
    await press('document-source');
    const fallback = await sourceFrame(6);
    assert.equal(fallback.viewer.sourceView.worker, false);
    assert(Math.abs(fallback.viewer.sourceView.y - place) <= 1);
    await workers.finish();
  }
  await press('document-close');
  await until((s) => !s.viewer.visible && !s.viewer.modal, 'Close the local report');
  await press(hostedCard);
  if (page) {
    const handed = await until(
      (s) => s.viewer.externalIntents === 1,
      'Record the explicit browser intent without launching it',
    );
    assert(!handed.viewer.visible && !handed.viewer.docked && !handed.viewer.modal);
    assert(!Object.keys(handed.controls).some((k) => k.startsWith('browser-')));
  } else {
    const retry = 'retry-published:' + connection.accountId + ':' + hosted.id;
    const denied = await until(
      (s) => s.viewer.errors === 1 && s.controls[retry],
      'Isolated native profile refuses real published pages',
    );
    assert(denied.viewer.docked && !denied.viewer.modal);
    assert.equal(denied.viewer.document, 'Field notes');
    assert.equal(denied.viewer.revision, 7);
    assert.equal(denied.viewer.externalIntents, 0);
    await shot('artifact-isolated');
    await press(retry);
    await until(
      (s) => s.viewer.errors === 1 && s.controls[retry],
      'Handle a second denied attempt',
    );
    const second = assistant({
      publishedArtifacts: [{ ...hosted, title: 'Updated field notes', revision: 1 }],
    });
    chat.messages.push(user('Update it.'), second);
    await patch();
    const latest = await until(
      (s) => s.viewer.document === 'Updated field notes' && s.controls[retry],
      'A later reply supersedes older revision seven',
      45000,
    );
    assert.equal(latest.viewer.revision, 1);
    await press('document-browser');
    const stillOpen = await until(
      (s) => s.viewer.externalIntents === 1,
      'Record an approved browser handoff',
    );
    assert(stillOpen.viewer.docked && !stillOpen.viewer.modal);
    await press('document-close');
    await until((s) => !s.viewer.docked && !s.viewer.errors, 'Discard the denied panel');
    await press('browser-' + second.id + ':published:' + connection.accountId + ':' + hosted.id);
    await until((s) => s.viewer.externalIntents === 2, 'Record a second explicit browser action');
  }
  assert(!existsSync(join(profile, 'claude-ai')));
  assert.deepEqual(external, []);
  console.log(name, 'passed relay revisions and published artifact intent isolation');
}
