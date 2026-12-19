// Reopen a completed run with twelve independent tasks. A wide graph
// initially preserves readable card size, then allows manual viewport
// changes without writing a new revision.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { runSchema } from '../../src/lib/workflow-model.ts';
import { workflowViewer } from './workflow-journey.mjs';

async function visible({ until, page, press, shot }) {
  if (page) await press('open-nav');
  await press('nav-workflow');
  await until((s) => s.controls['flow-item-0'], 'Show restored run');
  await press('flow-item-0');
  await until(
    (s) =>
      s.workflows?.dynamic &&
      s.workflows.status === 'completed' &&
      !s.drawer &&
      s.controls['close-workflow-chat'],
    'Resume the completed orchestrator',
  );
  if (page) await press('close-workflow-chat');
  let initial;
  const centered = (state) => {
    const canvas = state.controls['flow-canvas'];
    const first = state.controls['flow-card-0'];
    return (
      canvas &&
      first &&
      first[0] >= canvas[0] &&
      first[0] + first[2] <= canvas[0] + canvas[2] &&
      first[2] >= 125 &&
      !state.controls['flow-card-12'] &&
      (state.controls['flow-card-6'] ||
        state.controls['flow-card-7'] ||
        state.controls['flow-card-8'])
    );
  };
  await until((s) => {
    initial = s;
    return centered(s);
  }, 'Center the orchestrator while the last task is past the right edge');
  if (!page) {
    assert(initial.controls['workflow-chat'], 'Preserve the chat beside the graph');
    await shot('workflow-overview-initial');
    const occupied = initial.controls['flow-canvas'][2];
    await press('close-workflow-chat');
    await until(
      (s) =>
        !s.workflows.chat &&
        !s.controls['workflow-chat'] &&
        s.controls['flow-canvas']?.[2] > occupied + 250 &&
        s.controls['flow-zoom-2']?.[0] < initial.controls['flow-zoom-2'][0] - 250,
      'Reflow the graph and the Fit button before pressing it',
    );
  } else {
    await shot('workflow-overview-phone');
    await page.setViewportSize({ width: 1366, height: 768 });
    await until((s) => {
      initial = s;
      return centered(s) && s.controls['flow-canvas'][2] > 770;
    }, 'Resize without losing the first row');
    await pause(280);
    const [x, y, w, h] = initial.controls['flow-canvas'];
    // A tap on the last row of the minimap must pan the graph, even
    // when the same point in the main viewport lies over another card.
    await page.touchscreen.tap(x + w - 28, y + h - 65);
    await until(
      (s) => s.controls['flow-card-12'] && !s.controls['flow-card-0'],
      'Pan with the minimap',
    );
    await shot('workflow-overview-pan');
  }
  await press('flow-zoom-2');
  await until((s) => {
    const canvas = s.controls['flow-canvas'];
    if (!canvas) return false;
    return Array.from({ length: 13 }, (_, i) => s.controls['flow-card-' + i]).every(
      (box) => box && box[0] >= canvas[0] && box[0] + box[2] <= canvas[0] + canvas[2],
    );
  }, 'Fit all twelve task cards on the wider canvas');
  await shot('workflow-overview-fit');
}

export async function overview({ until, press, shot, device, relay, out }) {
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  const list = async () => (await device.call('v1/workflows/list', { since: 0 })).docs;
  const [previous] = await list();
  assert.equal(previous.kind, 'run');
  const id = previous.id;
  const read = async () =>
    (await device.call('v1/workflows/read', { ids: [id], events: { [id]: 0 } })).docs[0];
  const { body, revision } = await read();
  assert.equal(body.status, 'completed');
  assert.equal(body.tasks.length, 1);
  for (let i = 2; i <= 12; i++) {
    body.tasks.push({ ...body.tasks[0], id: 'asset-' + i, title: 'Asset ' + i, dependsOn: [] });
  }
  runSchema.parse(body);
  const saved = await device.call(
    'v1/workflows/' + id,
    { kind: 'run', expected: revision, body, events: [] },
    'PUT',
  );
  assert(saved.ok);
  await visible({ until, press, shot });
  for (const engine of [chromium, webkit]) {
    if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
    await workflowViewer(engine, relay, out, visible);
  }
  assert.equal((await read()).revision, saved.doc.revision);
  console.log('Readability, minimap navigation and full fit verified on the wide mission');
}
