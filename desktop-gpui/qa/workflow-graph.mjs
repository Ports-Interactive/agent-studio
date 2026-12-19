// Exercise the shared editor with browser mouse, touch and keyboard input.
// Each loopback workspace contains only a manual definition. No host is attached.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { pwaFixture } from '../relay-client/tests/fixture.mjs';
import { seedWorkflow, workflowViewer } from './workflow-journey.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(root, { recursive: true });
const out = mkdtempSync(join(root, 'workflow-edit-'));
console.log(out);
const center = ([x, y, w, h]) => [x + w / 2, y + h / 2];
const bottom = ([x, y, w, h]) => [x + w / 2, y + h];

async function edit({ until, page, press, shot, name }, { id, device }) {
  const read = async () =>
    (await device.call('v1/workflows/read', { ids: [id], events: {} })).docs[0];
  const current = () => page.evaluate(() => window.studioFrame);
  const card = async (i) =>
    (await until((s) => s.controls['flow-card-' + i], 'Show step ' + i)).controls['flow-card-' + i];
  const context = async (at) => {
    await page.mouse.click(...at, { button: 'right' });
    await until((s) => s.controls['flow-menu-0'], 'Context menu');
  };
  const drag = async (from, dx, dy) => {
    const [x, y] = from;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y + dy, { steps: 9 });
    await page.mouse.up();
  };
  const fit = async () => {
    await press('flow-zoom-2');
    await pause(350);
  };
  const saved = async (steps, links, revision) => {
    await until(
      (s) =>
        !s.workflows.error &&
        !s.workflows.pending &&
        s.workflows.revision > revision &&
        s.workflows.steps === steps &&
        s.workflows.links === links,
      'Save ' + steps + ' steps and ' + links + ' connections',
    );
    const doc = await read();
    assert.equal(doc.body.graph.nodes.length, steps);
    assert.equal(doc.body.graph.edges.length, links);
    return doc;
  };
  await press('open-nav');
  await press('nav-workflow');
  await until((s) => s.drawer && s.controls['flow-item-0'], 'Manual workflow');
  await press('flow-item-0');
  const initial = await until(
    (s) =>
      !s.drawer &&
      s.workflows.editing &&
      s.workflows.links === 4 &&
      s.controls['flow-canvas'] &&
      s.controls['flow-card-4'],
    'Load the graph',
  );
  const [x, y, w, h] = initial.controls['flow-canvas'];
  const origin = await card(1);
  const empty = [x + 24, y + h * 0.41];
  await drag(empty, 43, -35);
  await until((s) => {
    const shifted = s.controls['flow-card-1'];
    return shifted && shifted[0] > origin[0] + 30 && shifted[1] < origin[1] - 25;
  }, 'Pan by dragging the canvas');
  await page.keyboard.press('f');
  await until((s) => Math.abs(s.controls['flow-card-1']?.[0] - origin[0]) < 2, 'Refit by keyboard');
  await press('flow-zoom-0');
  await until((s) => s.controls['flow-card-1']?.[2] > origin[2] * 1.15, 'Zoom in');
  await fit();
  assert.equal((await read()).revision, 1);
  await shot('manual');
  await context(center(await card(4)));
  await shot('step-actions');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await until(
    (s) =>
      s.workflows.panel === 'step' && s.workflows.steps === 6 && s.controls['flow-close-settings'],
    'Duplicate an end step by keyboard',
  );
  await press('flow-close-settings');
  await fit();
  const duplicated = await saved(6, 4, 1);
  const [, , , , source, copy] = duplicated.body.graph.nodes;
  assert.notEqual(source.id, copy.id);
  assert.notEqual(source.key, copy.key);
  assert.equal(copy.type, 'end');
  assert.deepEqual(source.config, copy.config);
  assert.equal(copy.position.x - source.position.x, 40);
  await context(empty);
  await until((s) => s.controls['flow-menu-5'], 'Graph actions');
  await page.keyboard.press('End');
  await page.keyboard.press('ArrowUp');
  await page.keyboard.press('Enter');
  const arranged = await saved(6, 4, duplicated.revision);
  assert.notDeepEqual(arranged.body.graph.nodes[5].position, copy.position);
  await fit();
  await shot('arranged');
  const connect = async () => {
    await page.touchscreen.tap(...bottom(await card(0)));
    await page.touchscreen.tap(...center(await card(5)));
  };
  await connect();
  const connected = await saved(6, 5, arranged.revision);
  const extra = connected.body.graph.edges.at(-1);
  assert.equal(extra.source, 'start');
  assert.equal(extra.sourcePort, 'out');
  assert.equal(extra.target, copy.id);
  await connect();
  await pause(800);
  assert.equal((await read()).revision, connected.revision);
  assert.equal((await current()).workflows.issues, 0);
  await fit();
  await shot('new-path');
  const pick = center(await card(5));
  await drag(pick, pick[0] > x + w / 2 ? -32 : 32, 20);
  const moved = await saved(6, 5, connected.revision);
  assert.notDeepEqual(moved.body.graph.nodes[5].position, arranged.body.graph.nodes[5].position);
  await context(center(await card(5)));
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  const cleaned = await saved(5, 4, moved.revision);
  assert(!cleaned.body.graph.nodes.some((n) => n.id === copy.id));
  assert(!cleaned.body.graph.edges.some((e) => e.target === copy.id));
  await fit();
  await shot('restored');
  console.log(
    name,
    'Graph camera, duplicate, keyboard arrangement, touch connection, drag and delete persisted with the original branches intact',
  );
}

for (const engine of [chromium, webkit]) {
  if (process.env.STUDIO_TEST_WEB && engine.name() !== process.env.STUDIO_TEST_WEB) continue;
  const relay = await pwaFixture();
  try {
    const seed = await seedWorkflow(relay);
    await workflowViewer(engine, relay, out, (ui) => edit(ui, seed));
    assert(!relay.counts.get('POST /v1/jobs'));
  } finally {
    await relay.close();
  }
}
