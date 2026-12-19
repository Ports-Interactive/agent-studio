// Two real Codex app-server messages in two worker chats. The process is
// synthetic and refuses an unexpected answer or form value. Exercise the
// graph panel, the read-only worker card and the independent relay receipt.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { revealRequest, travelChecklist, workflowViewer } from './workflow-journey.mjs';

function definition(conn) {
  const body = travelChecklist();
  body.name = 'Questions for the trip';
  const [start, one, two, end] = body.graph.nodes;
  const ask = (node, title, prompt) => ({
    ...node,
    type: 'agent',
    title,
    config: { provider: 'codex', connectionId: conn.id, prompt },
  });
  body.graph.nodes = [
    start,
    ask(one, 'Choose a color', '[question]'),
    ask(two, 'Enter a project', '[form]'),
    { ...end, config: { ...end.config, output: '{{approve.output}}' } },
  ];
  body.graph.edges = body.graph.edges.slice(0, 3);
  body.graph.edges[2].sourcePort = 'out';
  body.automatic = false;
  return body;
}

async function run(ui, { relay, out, device, id, conn, prior, saved }) {
  const { page, until, press, shot, enter, name } = ui;
  if (page) await press('open-nav');
  await press('nav-workflow');
  await until((s) => s.controls['flow-item-0'], 'Choose workflow');
  await press('flow-item-0');
  await until(
    (s) => s.workflows?.editing && s.workflows.steps === 4 && !s.workflows.issues && !s.drawer,
    'Open graph',
  );
  await press('flow-run');
  await press('flow-confirm');
  await until(
    (s) =>
      s.workflows?.status === 'running' &&
      s.workflows.panel === 'history' &&
      !s.controls['open-workflow-notice'] &&
      s.controls['flow-answer-0'] &&
      s.controls['flow-worker-0'],
    'The first worker asks from the history panel',
    45000,
  );
  const plannedViewport = page?.viewportSize();
  if (page) {
    const { width } = plannedViewport;
    await until((s) => {
      const sheet = s.controls['flow-history-sheet'];
      const pause = s.controls['flow-pause'];
      // The probe measures the content box of both outlined elements.
      const border = 2;
      return (
        sheet && pause && Math.abs(sheet[2] + border - (width - 36)) < 1 && pause[3] + border === 32
      );
    }, 'A full-width action sheet and compact workflow toolbar on the phone');
  }
  await shot('worker-awaiting-answer');
  if (process.argv.includes('--workflow-reference')) {
    const { workerReference } = await import('./workflow-reference.mjs');
    await workerReference({ relay, out, name });
  }
  await press('flow-worker-0');
  let frame;
  await until((s) => {
    frame = s;
    return (
      s.workflows.chat &&
      s.controls['workflow-owned'] &&
      s.controls['location-0'] &&
      s.controls['location-1'] &&
      s.controls['location-2'] &&
      s.controls.model &&
      s.controls.effort &&
      s.controls['close-workflow-chat'] &&
      s.controls['answer-0']
    );
  }, 'Read only worker with fixed location and full agent settings');
  const readonly = (state) => {
    for (const key of [
      'submit',
      'chat-history',
      'chat-snooze',
      'chat-pin',
      'chat-fork',
      'plan-mode',
      'workflow-home',
    ]) {
      assert(!state.controls[key], key + ' must be absent on an owned worker with no assistant');
    }
  };
  readonly(frame);
  await shot('worker-owned');
  await fixedSettings(ui, readonly);
  if (frame.controls['conversation-actions']) {
    await press('conversation-actions');
    await until((s) => {
      frame = s;
      return !!s.controls['model-context'];
    }, 'Worker offers Model context');
    readonly(frame);
    await press('conversation-actions');
    await until((s) => !s.controls['model-context'], 'Dismiss worker actions');
  } else {
    assert(frame.controls['model-context']);
  }
  await press('close-workflow-chat');
  await until(
    (s) => !s.workflows.chat && s.controls['flow-answer-0'] && !s.controls['answer-0'],
    'Return to the same request',
  );
  await press('flow-answer-0');
  await press('flow-submit-answers-ready');
  await until(
    (s) => {
      frame = s;
      return (
        !s.controls['flow-answer-0'] &&
        s.controls['flow-interview-field-0'] &&
        s.controls['flow-interview-accept']
      );
    },
    'The second worker asks for the project',
    45000,
  );
  await shot('worker-awaiting-form');
  await press('flow-interview-accept');
  await pause(200);
  await until((s) => {
    frame = s;
    return s.controls['flow-interview-field-0'] && s.controls['flow-interview-accept'];
  }, 'Blank form stays open');
  frame = await revealRequest('flow-interview-field-0', ui);
  const [x, y, width, height] = frame.controls['flow-interview-field-0'];
  const tx = x + width / 2,
    ty = y + height - 15;
  if (page) {
    await page.touchscreen.tap(tx, ty);
    await page.waitForFunction(() =>
      ['INPUT', 'TEXTAREA'].includes(document.activeElement?.tagName),
    );
    // Mobile emulation does not open the iOS keyboard. Constrain the
    // available height while the actual input is focused instead.
    const height = 510;
    await page.setViewportSize({ ...plannedViewport, height });
    await until((s) => {
      const sheet = s.controls['flow-history-sheet'];
      return sheet && sheet[1] + sheet[3] <= height && s.controls['flow-interview-accept'];
    }, 'The request remains inside the reduced viewport');
    await page.keyboard.insertText('Horizon');
    await revealRequest('flow-interview-accept', ui);
    await shot('worker-form-above-keyboard');
  } else await enter(tx, ty, 'Horizon');
  await pause(180);
  await press('flow-interview-accept');
  await until(
    (s) =>
      s.workflows.status === 'completed' &&
      !s.controls['open-workflow-notice'] &&
      !s.workflows.error &&
      !s.controls['flow-interview-field-0'] &&
      !s.running &&
      !s.saving,
    'Finish the run and retire the form',
    45000,
  );
  if (page) {
    await page.setViewportSize(plannedViewport);
    await until((s) => {
      const sheet = s.controls['flow-history-sheet'];
      return (
        sheet &&
        Math.abs(sheet[2] + 2 - 0.48 * (plannedViewport.width - 20)) < 1 &&
        sheet[1] + sheet[3] > 510
      );
    }, 'Finished history leaves the graph visible at its left');
  }
  await shot('worker-answered');
  const runs = (await device.call('v1/workflows/list', { since: 0 })).docs.filter(
    (d) => d.kind === 'run',
  );
  assert.equal(runs.length, prior.size + 1);
  const latest = runs.find((d) => !prior.has(d.id));
  assert(latest);
  prior.add(latest.id);
  const run = (
    await device.call('v1/workflows/read', { ids: [latest.id], events: { [latest.id]: 0 } })
  ).docs[0].body;
  assert.equal(run.definition.id, id);
  assert.equal(run.status, 'completed');
  assert.equal(run.activations.length, 4);
  assert.equal(run.agents.length, 2);
  const records = run.agents.map((a) => saved().chats.find((c) => c.id === a.conversationId));
  for (const c of records) {
    assert.equal(c.settings.connectionId, conn.id);
    assert.equal(c.messages.length, 2);
    assert.equal(c.messages[0].sentBy, 'workflow');
    assert.equal(c.messages[1].status, 'complete');
  }
  const answer = records[0].messages[1].questions[0];
  assert.equal(answer.status, 'answered');
  assert.deepEqual(answer.response.answers, [{ id: 'paint', values: ['Blue'] }]);
  assert.equal(records[1].messages[1].elicitations[0].status, 'accepted');
  assert(!/Horizon|Enter a project|requestedSchema/.test(JSON.stringify(records[1].messages)));
  console.log(name, 'worker card, question and private form passed');
  await archivedPlan({ until, press, shot, name, device, workerId: records[0].id, readonly });
}

async function fixedSettings({ until, press }, readonly) {
  for (const key of ['location-0', 'location-1', 'location-2', 'model', 'effort']) {
    await press(key);
    await pause(160);
    await until(
      (s) => {
        readonly(s);
        assert(s.controls['workflow-owned'] && s.workflows.chat);
        assert(!s.panel, key + ' must not open a picker');
        assert(
          !Object.keys(s.controls).some((k) =>
            /^(env-|project-(?:standalone|browse|\d)|agent-[a-f0-9-]{36}$)/i.test(k),
          ),
          key + ' must not offer to change a workflow worker',
        );
        return true;
      },
      'Keep ' + key + ' fixed',
    );
  }
}

// Exercise a restored 1.x run whose worker had used Plan mode. New workers
// start in Build, so seed the old proposal after the synthetic run completed.
// The owned reply can be read but cannot launch an implementation.
async function archivedPlan({ until, press, shot, name, device, workerId, readonly }) {
  const deadline = Date.now() + 30000;
  for (;;) {
    if (Date.now() >= deadline) throw Error('The completed worker was not synchronized');
    const { revision, chats } = await device.call('v1/state/chats', { ids: [workerId] });
    const chat = chats.find((c) => c.id === workerId);
    if (!chat || chat.messages.at(-1).status !== 'complete') {
      await pause(120);
      continue;
    }
    assert.equal(chat.messages.length, 2);
    const answer = chat.messages[1];
    assert.equal(answer.settings.provider, 'codex');
    answer.settings.planMode = true;
    chat.settings.planMode = true;
    answer.proposedPlans = [
      {
        id: randomUUID(),
        revision: 1,
        text: 'Inspect the saved itinerary.',
        complete: true,
        truncated: false,
      },
    ];
    chat.updatedAt = new Date().toISOString();
    try {
      const receipt = await device.call('v1/state/patch', { revision, upsert: [chat] });
      assert.equal(receipt.revision, revision + 1);
      break;
    } catch (e) {
      if (e?.message !== 'Test relay request failed (409)') throw e;
      await pause(120);
    }
  }
  await press('flow-close-history');
  await until((s) => s.workflows.panel === 'closed', 'Return to the completed graph');
  await press('flow-zoom-2');
  await pause(350);
  await press('flow-worker-link-1-0');
  await until((s) => {
    if (
      !s.controls['workflow-owned'] ||
      !s.controls['proposed-plan'] ||
      s.loadingChat ||
      !s.plan ||
      s.messages !== 2 ||
      s.saving
    )
      return false;
    readonly(s);
    assert(!s.controls['implement-plan'], 'The worker must not start another reply');
    assert(
      !Object.keys(s.controls).some((k) => /^(rewind-|retry-reply|undo-edits-|fork-)/.test(k)),
    );
    return true;
  }, 'Read a complete historical plan without being able to implement it');
  await shot('worker-readonly-plan');
  await fixedSettings({ until, press }, readonly);
  await press('close-workflow-chat');
  await until((s) => !s.workflows.chat && !s.running, 'No implementation launched');
  console.log(name, 'read-only proposal passed');
}

export async function agentQuestions({
  relay,
  out,
  until,
  press,
  enter,
  input,
  saved,
  shot,
  device,
  conn,
}) {
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  const id = randomUUID();
  const reply = await device.call(
    'v1/workflows/' + id,
    { kind: 'definition', body: definition(conn), expected: null, events: [] },
    'PUT',
  );
  assert(reply.ok);
  const world = { relay, out, device, id, conn, saved, prior: new Set() };
  await run({ until, press, enter, input, shot, name: 'desktop' }, world);
  await press('nav-agent');
  await until(
    (s) =>
      !s.workflows.visible &&
      !s.messages &&
      !Object.keys(s.controls).some((k) => /^open-[a-f0-9-]{36}$/.test(k)),
    'Only workflow chats exist and Active stays empty',
  );
  if (process.argv.includes('--native-only')) return;
  for (const engine of [chromium, webkit]) {
    if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
    await workflowViewer(engine, relay, out, (ui) => run(ui, world));
  }
}
