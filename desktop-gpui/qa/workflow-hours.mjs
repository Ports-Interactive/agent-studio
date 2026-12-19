// Browser edits alone. This isolated workspace has no registered desktop or
// scheduler. Reject all job requests and never write to the system clipboard.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { pwaFixture } from '../relay-client/tests/fixture.mjs';
import { workflowViewer, seedWorkflow } from './workflow-journey.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(root, { recursive: true });
const out = mkdtempSync(join(root, 'workflow-hours-'));
console.log(out);
async function controls({ page, until, press, shot, name, visible }, { id, device }) {
  const read = async () =>
    (await device.call('v1/workflows/read', { ids: [id], events: {} })).docs[0];
  let revision = 1;
  const saved = async (reason) => {
    await until(
      (s) => s.workflows.revision > revision && !s.workflows.error && !s.workflows.pending,
      reason,
    );
    const doc = await read();
    assert.equal(doc.revision, revision + 1);
    revision = doc.revision;
    return doc.body;
  };
  const select = async (key, option) => {
    await visible(key);
    await press(key);
    await until((s) => s.controls['flow-option-' + option], 'Open ' + key);
    await press('flow-option-' + option);
    await until((s) => !s.controls['flow-option-0'], 'Close ' + key);
    return saved('Save ' + key + ' option ' + option);
  };
  const config = (body) => body.graph.nodes[0].config;
  const schedule = (body) => config(body).schedules[0];
  await page.route('**/v1/jobs*', (route) => route.abort());
  await page.evaluate((id) => {
    let previous = '';
    const capture = (window.workflowCopies = { writes: 0, valid: true, rotated: false });
    const writeText = (text) => {
      capture.writes++;
      const prefix = location.origin + '/v1/hooks/' + id + '/start/';
      capture.valid &&=
        text.startsWith(prefix) && text.slice(prefix.length).length >= 16 && !text.includes('•');
      if (capture.writes === 1)
        return Promise.reject(new DOMException('Declined', 'NotAllowedError'));
      capture.rotated = !!previous && text !== previous;
      previous = text;
      return Promise.resolve();
    };
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
  }, id);
  await press('open-nav');
  await press('nav-workflow');
  await press('flow-item-0');
  await until(
    (s) => !s.drawer && s.workflows.editing && s.controls['flow-settings'],
    'Open definition',
  );
  await press('flow-settings');
  await press('flow-automatic');
  assert.equal((await saved('Pause automatic starts')).automatic, false);
  await shot('automatic-off');
  await press('flow-close-settings');
  await press('flow-card-0');
  await until(
    (s) => s.workflows.panel === 'step' && s.controls['flow-trigger'],
    'Edit manual trigger',
  );
  const initial = await select('flow-trigger', 1);
  assert.equal(config(initial).trigger, 'schedule');
  assert.equal(initial.automatic, false);
  const first = schedule(initial);
  assert(first.enabled && first.id && Date.parse(first.since) > 0);
  const updated = await select('flow-overlap', 2);
  assert.equal(config(updated).overlap, 'queue');
  assert.equal(schedule(updated).since, first.since);
  const active = await select('flow-active-hours', 1);
  assert.deepEqual(config(active).hours.days, [1, 2, 3, 4, 5]);
  assert.equal(config(active).hours.timezone, first.timezone);
  assert(Date.parse(schedule(active).since) > Date.parse(first.since));
  await visible('flow-active-day-2');
  await press('flow-active-day-2');
  const fewer = await saved('Change the active weekdays');
  assert.deepEqual(config(fewer).hours.days, [1, 3, 4, 5]);
  assert(Date.parse(schedule(fewer).since) > Date.parse(schedule(active).since));
  await shot('schedule-hours');
  await press('flow-close-settings');
  await press('flow-settings');
  await press('flow-automatic');
  const resumed = await saved('Resume without backfilling paused time');
  assert.notEqual(resumed.automatic, false);
  assert.equal(schedule(resumed).id, first.id);
  assert(Date.parse(schedule(resumed).since) > Date.parse(schedule(fewer).since));
  await press('flow-close-settings');
  await press('flow-card-0');
  await until(
    (s) => s.workflows.panel === 'step' && s.controls['flow-trigger'],
    'Return to trigger',
  );
  const hook = await select('flow-trigger', 4);
  assert.equal(config(hook).trigger, 'webhook');
  assert(config(hook).webhook.secret.length >= 16);
  await visible('flow-copy-webhook');
  await press('flow-copy-webhook');
  await until((s) => s.warning, 'Show refused clipboard action');
  await press('flow-copy-webhook');
  await press('flow-new-webhook');
  const changed = await saved('Regenerate the private URL');
  assert(config(changed).webhook.secret !== config(hook).webhook.secret);
  await press('flow-copy-webhook');
  await pause(150);
  assert.deepEqual(await page.evaluate(() => window.workflowCopies), {
    writes: 3,
    valid: true,
    rotated: true,
  });
  assert.equal((await device.call('v1/workflows/list', { since: 0 })).docs.length, 1);
  console.log(
    name,
    'verified paused starts, overlap, active days, schedule restart and private webhook URL rotation',
  );
}
for (const engine of [chromium, webkit]) {
  if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
  const relay = await pwaFixture();
  try {
    const fixture = await seedWorkflow(relay);
    await workflowViewer(engine, relay, out, (ui) => controls(ui, fixture));
    assert(!relay.counts.get('POST /v1/jobs'));
  } finally {
    await relay.close();
  }
}
