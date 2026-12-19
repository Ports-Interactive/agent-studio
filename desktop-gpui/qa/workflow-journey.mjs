// Imported by the paired workspace QA on its isolated desktop. The only
// execution target is the fixture's real workflow driver. No provider step,
// shell, trigger scheduler, production profile or public relay is involved.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { testDevice } from '../relay-client/tests/fixture.mjs';
import { launch, phone } from './phone.mjs';
import { scroller } from './scroll.mjs';

const destination = 'São Paulo';
const name = 'Travel checklist';

export function travelChecklist() {
  const now = new Date().toISOString();
  const actor = { kind: 'user' };
  const step = (key, type, title, x, y, config) => ({
    id: key,
    key,
    type,
    title,
    position: { x, y },
    config,
    onError: 'stop',
    retries: 0,
    retryDelay: 30,
    notes: '',
  });
  const edge = (source, target, sourcePort = 'out') => ({
    id: randomUUID(),
    source,
    target,
    sourcePort,
  });
  return {
    name,
    description: '',
    createdAt: now,
    updatedAt: now,
    createdBy: actor,
    updatedBy: actor,
    runsOn: '',
    elsewhere: true,
    graph: {
      nodes: [
        step('start', 'start', 'Manual', 144, 0, {
          trigger: 'manual',
          inputs: [
            {
              name: 'city',
              label: 'Destination',
              default: destination,
              multiline: false,
            },
          ],
        }),
        step('route', 'ask', 'Choose a route', 144, 160, {
          header: 'Route',
          question: 'How should we get to {{input.city}}?',
          choices: ['Train', 'Bus', 'Plane'],
          multiple: false,
        }),
        step('approve', 'confirm', 'Approve the route', 144, 320, {
          header: 'Approval',
          question: 'Continue to {{input.city}} by {{route.output}}?',
          approve: 'Approve',
          reject: 'Reject',
        }),
        step('finish', 'end', 'Share itinerary', 0, 480, {
          status: 'completed',
          output: 'Route confirmed to {{input.city}} by {{route.output}}.',
        }),
        step('later', 'end', 'Try again later', 288, 480, {
          status: 'completed',
          output: 'Rejected',
        }),
      ],
      edges: [
        edge('start', 'route'),
        edge('route', 'approve'),
        edge('approve', 'finish', 'approved'),
        edge('approve', 'later', 'rejected'),
      ],
    },
  };
}

export async function seedWorkflow(relay) {
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  const device = testDevice(relay);
  const index = await device.call('v1/workflows/list', { since: 0 });
  assert.equal(index.docs.length, 0, 'This journey needs a fresh disposable relay');
  const id = randomUUID();
  await device.call(
    'v1/workflows/' + id,
    {
      kind: 'definition',
      body: travelChecklist(),
      events: [],
      expected: null,
    },
    'PUT',
  );
  return { device, id, seen: new Set() };
}

export function verifyTrip(run, approved) {
  assert.equal(run.mode, 'static');
  assert.equal(run.status, 'completed');
  assert.equal(run.inputs.city, destination);
  assert.deepEqual(
    run.questions.map((q) => q.status),
    ['answered', 'answered'],
  );
  assert.deepEqual(
    run.questions.map((q) => q.answers[0].values),
    [['Train'], [approved ? 'Approve' : 'Reject']],
  );
  assert.deepEqual(
    run.activations.map((a) => a.nodeId),
    ['start', 'route', 'approve', approved ? 'finish' : 'later'],
  );
  assert.equal(run.activations[1].output.text, 'Train');
  assert.equal(run.activations[2].output.port, approved ? 'approved' : 'rejected');
  assert.equal(
    run.activations[3].output.text,
    approved ? 'Route confirmed to ' + destination + ' by Train.' : 'Rejected',
  );
}

async function receipt({ device, id, seen }, approved) {
  const list = await device.call('v1/workflows/list', { since: 0 });
  const runs = list.docs.filter((d) => d.kind === 'run' && !seen.has(d.id));
  assert.equal(runs.length, 1, 'A single new run, including after viewer reconnects');
  const runId = runs[0].id;
  const response = await device.call('v1/workflows/read', { ids: [runId], events: { [runId]: 0 } });
  const run = response.docs[0].body;
  assert.equal(run.definition.id, id);
  verifyTrip(run, approved);
  seen.add(runId);
}

// The question area and the history timeline scroll independently. Use
// real wheel or touch gestures on the question area's inner padding so
// the text editor cannot consume the drag. Coordinates come from GPUI.
export async function revealRequest(key, { until, input, page }) {
  const read = async () => {
    let current;
    await until((s) => {
      current = s;
      return !!s.controls[key] && !!s.controls['flow-waiting'];
    }, 'Locate pending control ' + key);
    return current;
  };
  const scroll = scroller(
    {
      page,
      input,
      state: async () => {
        const [x, y, , h] = (await read()).controls['flow-waiting'];
        return { controls: { padding: [x + 18, y + 4, 8, h - 8] } };
      },
    },
    'padding',
  );
  for (let i = 0; i < 8; i++) {
    const state = await read();
    const [, top, , height] = state.controls['flow-waiting'];
    const [, y, , h] = state.controls[key];
    const point = y + (key.startsWith('flow-interview-field-') ? h - 15 : h / 2);
    if (point > top + 2 && point < top + height - 2) return state;
    await scroll(point - (top + height / 2));
  }
  throw Error('The pending control could not be scrolled into view: ' + key);
}

export const requestButton = (key) =>
  typeof key === 'string' &&
  /^flow-(?:answer-|worker-\d|interview-|submit-answers|approve|reject)/.test(key);

export async function workflowRun({ until, press, shot }, approved) {
  const wait = (test, reason) =>
    until(
      (state) => {
        const wf = state.workflows;
        if (!wf) return false;
        assert(!JSON.stringify(wf).includes(name) && !JSON.stringify(wf).includes(destination));
        return test(wf, state.controls || {});
      },
      reason,
      45000,
    );
  await wait((w, c) => w.count > 0 && c['flow-item-0'], 'Workflow list');
  await press('flow-item-0');
  await wait(
    (w, c) => w.visible && !w.error && w.editing && w.steps === 5 && !w.issues && c['flow-card-1'],
    'Five valid steps',
  );
  await shot('workflow-graph');
  await press('flow-card-1');
  await wait(
    (w, c) => w.panel === 'step' && c['flow-step-title'] && c['flow-step-question'],
    'Open Ask settings by clicking the graph',
  );
  await shot('workflow-editor');
  await press('flow-close-settings');
  await wait((w, c) => w.panel === 'closed' && c['flow-run'], 'Leave the step settings');
  await press('flow-run');
  await wait((w, c) => w.modal && c['flow-confirm'], 'Manual inputs');
  await shot('workflow-inputs');
  await press('flow-confirm');
  await wait(
    (w, c) =>
      !w.modal &&
      w.status === 'running' &&
      w.questions === 1 &&
      w.answers === 0 &&
      c['flow-answer-0'],
    'Wait for the first question',
  );
  await shot('workflow-ask');
  await press('flow-answer-0');
  await press('flow-submit-answers-ready');
  const choice = approved ? 'flow-approve' : 'flow-reject';
  await wait(
    (w, c) => w.questions === 1 && w.answers === 1 && c[choice],
    'Ask before taking a branch',
  );
  await shot('workflow-confirm');
  await press(choice);
  await wait(
    (w) =>
      !w.error &&
      w.status === 'completed' &&
      w.questions === 0 &&
      w.answers === 2 &&
      w.activations === 4,
    'Complete the selected branch',
  );
  await wait((w, c) => w.entries === 5 && c['flow-entry-3'], 'Completed step history and receipt');
  await shot('workflow-history');
  await press('flow-entry-3');
  await wait((w, c) => c['flow-expanded-3'], 'Read the chosen end step');
  await shot('workflow-expanded');
  await press('flow-entry-3');
  await wait((w, c) => !c['flow-expanded-3'], 'Collapse the end step');
  await press('flow-close-history');
  await wait((w, c) => w.panel === 'closed' && c['flow-card-1'], 'Return to the canvas');
  await press('flow-zoom-2');
  await pause(350);
  await press('flow-card-1');
  await wait(
    (w, c) =>
      w.panel === 'history' &&
      w.entries === 1 &&
      c['flow-entry-1'] &&
      !c['flow-entry-3'] &&
      c['flow-clear-filter'],
    'Filter history to the selected step',
  );
  await shot('workflow-filtered-history');
  await press('flow-clear-filter');
  await wait((w, c) => w.entries === 5 && !c['flow-clear-filter'], 'Show the whole history');
  await press('flow-history');
  await wait((w, c) => w.panel === 'closed' && !c['flow-entry-3'], 'Hide History');
  await press('flow-history');
  await wait(
    (w, c) => w.panel === 'history' && w.entries === 5 && c['flow-entry-3'],
    'Restore History',
  );
}

export async function workflowViewer(engine, relay, out, exercise) {
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await launch(engine);
  try {
    const context = await browser.newContext(phone);
    const page = await context.newPage();
    await context.route(/^https?:\/\//, (route) =>
      new URL(route.request().url()).origin === relay.origin ? route.continue() : route.abort(),
    );
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.name));
    const until = async (test, reason, ms = 30000) => {
      const end = Date.now() + ms;
      while (Date.now() < end) {
        const s = await page.evaluate(() => window.studioFrame);
        assert.deepEqual(errors, []);
        if (s && test(s)) return s;
        await pause(80);
      }
      const frame = await page.evaluate(() => window.studioFrame);
      console.log(
        engine.name(),
        reason,
        frame?.relay,
        frame?.ready,
        frame?.workflows,
        Object.keys(frame?.controls || {}),
      );
      if (frame?.ready) await shot('workflow-failure');
      throw Error(engine.name() + ' ' + reason);
    };
    const press = async (key) => {
      const frame = requestButton(key)
        ? await revealRequest(key, { until, page })
        : await until((s) => s.controls?.[key], 'Locate ' + key);
      const [x, y, w, h] = frame.controls[key];
      assert(w > 0 && h > 0);
      const { width, height } = page.viewportSize();
      assert(
        x + w / 2 >= 0 && x + w / 2 < width && y + h / 2 >= 0 && y + h / 2 < height,
        'Inside the phone viewport: ' + key,
      );
      await page.touchscreen.tap(x + w / 2, y + h / 2);
      await pause(140);
    };
    const shot = async (stage) => {
      await pause(280);
      await page.screenshot({
        path: join(out, engine.name() + '-' + stage + '.png'),
        scale: 'css',
      });
      console.log(engine.name(), stage);
    };
    await page.goto(relay.origin + '/?qa=1');
    const login = async (token) => {
      const gate = await until(
        (s) => !s.ready && s.relay === 'Disconnected' && s.controls?.pair,
        'Disposable viewer sign-in',
        45000,
      );
      assert(!gate.controls['open-nav']);
      if (token === relay.key) await shot('workflow-login');
      const [x, y, w] = gate.controls.pair;
      await page.touchscreen.tap(x + w / 2, y - 29);
      await page.waitForFunction(() =>
        ['TEXTAREA', 'INPUT'].includes(document.activeElement?.tagName),
      );
      await page.keyboard.insertText(token);
      await pause(200);
      await press('pair');
      await until((s) => s.ready && s.controls?.['open-nav'], 'Verified viewer');
    };
    await login(relay.key);
    // A phone inspector occupies the canvas below its fixed heading.
    // Use the common pointer gesture, supported on emulated mobile WebKit.
    const { width, height } = page.viewportSize();
    const scroll = scroller(
      {
        page,
        state: () => ({
          controls: { settings: [width * 0.6, height * 0.42, width * 0.4, height * 0.5] },
        }),
      },
      'settings',
    );
    const visible = async (key) => {
      for (let i = 0; i < 12; i++) {
        const box = await page.evaluate((key) => window.studioFrame.controls[key], key);
        if (box && box[1] + box[3] / 2 > 95 && box[1] + box[3] / 2 < height - 25) return;
        await scroll(box && box[1] < 95 ? -180 : 180);
      }
      throw Error('Could not scroll to ' + key);
    };
    try {
      await exercise({ until, press, shot, page, visible, login, name: engine.name() });
    } catch (error) {
      if (!page.isClosed()) await shot('workflow-failure').catch(() => {});
      throw error;
    }
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
}

export async function exerciseWorkflows({ relay, out, until, press, shot }) {
  const check = await seedWorkflow(relay);
  await press('nav-workflow');
  await workflowRun({ until, press, shot }, true);
  await receipt(check, true);
  await press('nav-agent');
  for (const engine of [chromium, webkit]) {
    if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
    await workflowViewer(engine, relay, out, async ({ until, press, shot, page }) => {
      const approve = engine === webkit;
      await press('open-nav');
      await press('nav-workflow');
      await workflowRun({ until, press, shot }, approve);
      await receipt(check, approve);
      // The saved run list and the graph share a keyboard scope. Verify
      // the picker handles Enter before the canvas or chat does.
      await press('flow-back');
      await until(
        (s) => s.workflows.editing && s.controls['flow-runs'],
        'Return to the definition',
      );
      await press('flow-runs');
      await shot('workflow-run-list');
      await page.keyboard.press('Home');
      await page.keyboard.press('Enter');
      await until(
        (s) =>
          !s.workflows.editing &&
          s.workflows.status === 'completed' &&
          s.workflows.answers === 2 &&
          s.controls['flow-back'],
        'Open a saved run by keyboard',
      );
      assert.equal(
        (await check.device.call('v1/workflows/list', { since: 0 })).docs.filter(
          (d) => d.kind === 'run',
        ).length,
        check.seen.size,
      );
      console.log(engine.name(), 'verified saved workflow', approve ? 'approval' : 'rejection');
    });
  }
}
