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

// Mobile WebKit exposes taps through Playwright. For drags use real canvas
// event handlers and the same pointer coordinates as the app. The frame before
// release lets the test distinguish a cancelled drag from an ignored gesture.
async function touch(page, from, to, preview, cancel = false) {
  const step = (phase) =>
    page.evaluate(
      async ({ from, to, phase }) => {
        const target = document.elementFromPoint(...from);
        if (!(target instanceof HTMLCanvasElement)) throw Error('Gesture must reach the canvas');
        const dispatch = (type, ratio) => {
          const event = new PointerEvent(type, {
            view: window,
            bubbles: true,
            cancelable: true,
            pointerType: 'touch',
            pointerId: 93,
            isPrimary: true,
            clientX: from[0] + (to[0] - from[0]) * ratio,
            clientY: from[1] + (to[1] - from[1]) * ratio,
            buttons: type === 'pointerdown' || type === 'pointermove' ? 1 : 0,
          });
          target.dispatchEvent(event);
        };
        if (phase === 'move') {
          dispatch('pointerdown', 0);
          for (let i = 1; i <= 11; i++) {
            await new Promise(requestAnimationFrame);
            dispatch('pointermove', i / 11);
          }
        } else {
          dispatch(phase, 1);
        }
        await new Promise(requestAnimationFrame);
      },
      { from, to, phase },
    );
  await step('move');
  try {
    await preview?.();
  } finally {
    await step(cancel ? 'pointercancel' : 'pointerup');
  }
  await pause(200);
}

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
  // Moving the duplicate must not pan the camera or move another card.
  const original = await card(5);
  const startBox = await card(0);
  const [tx, ty] = center(original);
  const dx = tx > x + w / 2 ? -24 : 24;
  const preview = () =>
    until((s) => {
      const pos = s.controls['flow-card-5'];
      const start = s.controls['flow-card-0'];
      return (
        pos &&
        start &&
        Math.abs(pos[0] - original[0] - dx) < 2 &&
        Math.abs(start[0] - startBox[0]) < 2
      );
    }, 'Preview the touched card without moving the camera');
  await touch(page, [tx, ty], [tx + dx, ty - 13], preview, true);
  await until(
    (s) => Math.abs(s.controls['flow-card-5']?.[0] - original[0]) < 2,
    'Cancelled touch restores the card',
  );
  assert.equal((await read()).revision, moved.revision);
  await touch(page, [tx, ty], [tx + dx, ty - 13], preview);
  const repositioned = await saved(6, 5, moved.revision);
  assert.notDeepEqual(
    repositioned.body.graph.nodes[5].position,
    moved.body.graph.nodes[5].position,
  );
  assert.deepEqual(repositioned.body.graph.nodes[0], moved.body.graph.nodes[0]);
  await touch(page, bottom(await card(1)), center(await card(5)));
  const linked = await saved(6, 6, repositioned.revision);
  const finger = linked.body.graph.edges.at(-1);
  assert.equal(finger.source, 'route');
  assert.equal(finger.sourcePort, 'out');
  assert.equal(finger.target, copy.id);
  const held = center(await card(5));
  await touch(page, held, held, () =>
    until((s) => s.controls['flow-menu-0'], 'Holding a touched step opens its actions'),
  );
  await page.keyboard.press('Escape');
  await until((s) => !s.controls['flow-menu-0'], 'Dismiss touch actions');
  assert.equal((await read()).revision, linked.revision);
  await context(center(await card(5)));
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  const cleaned = await saved(5, 4, linked.revision);
  assert(!cleaned.body.graph.nodes.some((n) => n.id === copy.id));
  assert(!cleaned.body.graph.edges.some((e) => e.target === copy.id));
  await fit();
  await shot('restored');

  // A single side width is remembered per device, for workflow settings,
  // step settings and run history, without rewriting the definition.
  await press('flow-settings');
  await until(
    (s) => s.controls['flow-close-settings'] && !s.controls['flow-resize-side'],
    'The narrow panel overlays the canvas and has no resize handle',
  );
  const phone = page.viewportSize();
  await page.setViewportSize({ width: 1460, height: 870 });
  const divider = 'flow-resize-side';
  const canvas = 'flow-canvas';
  await until((s) => {
    const gutter = s.controls[divider];
    const graph = s.controls[canvas];
    return gutter && graph && graph[2] > 440 && Math.abs(graph[0] + graph[2] - gutter[0]) < 2;
  }, 'The graph and inspector share a resize handle');
  await pause(300);
  const before = (await current()).controls[canvas][2];
  const changed = (offset, reason) =>
    until(
      (s) => s.controls[divider] && Math.abs(s.controls[canvas]?.[2] - before - offset) < 2,
      reason,
    );
  await page.mouse.click(...center((await current()).controls[divider]));
  await page.keyboard.press('Shift+ArrowRight');
  await changed(50, 'Right hands 50 pixels to the canvas');
  await page.keyboard.press('ArrowLeft');
  await changed(40, 'Left hands ten back to the inspector');
  await press('flow-close-settings');
  await until((s) => !s.controls[divider], 'Close the panel');
  await press('flow-settings');
  const again = await changed(40, 'Remember the adjusted width');
  await drag(center(again.controls[divider]), -60, 0);
  const movedGrip = await changed(-20, 'Drag to enlarge the inspector');
  await page.mouse.move(...center(movedGrip.controls[divider]));
  await page.mouse.down();
  await page.mouse.move(
    center(movedGrip.controls[divider])[0] + 75,
    center(movedGrip.controls[divider])[1],
    { steps: 10 },
  );
  await changed(55, 'Preview a narrower panel');
  await page.keyboard.press('Escape');
  await page.mouse.up();
  await changed(-20, 'Cancel the drag without closing the inspector');
  await page.keyboard.press('Enter');
  const reset = await changed(0, 'Reset the inspector to its automatic width');
  const [gx, gy] = center(reset.controls[divider]);
  const adjusting = () => changed(-38, 'Touch adjusts the divider while the finger is down');
  await touch(page, [gx, gy], [gx - 38, gy], adjusting, true);
  await changed(0, 'Cancelling the gesture restores the automatic width');
  await touch(page, [gx, gy], [gx - 38, gy], adjusting);
  await changed(-38, 'Accept the adjusted width');
  await page.keyboard.press('Enter');
  await changed(0, 'Reset the width after touch');
  await shot('wide-settings');
  await page.setViewportSize(phone);
  await until(
    (s) => s.controls['flow-close-settings'] && !s.controls[divider],
    'Switch back to a phone overlay',
  );
  await press('flow-close-settings');
  assert.equal((await read()).revision, cleaned.revision);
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
