// All interaction occurs against the native QA profile, simulated Codex and
// a new loopback 1.x relay. Both questions are answered by real GPUI controls.
import assert from 'node:assert/strict';
import { chromium, webkit } from 'playwright';
import { setTimeout as pause } from 'node:timers/promises';
import { workflowViewer } from './workflow-journey.mjs';

export async function tools({ relay, out, until, press, send, saved, shot, device, conn }) {
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  const list = async () => (await device.call('v1/workflows/list', { since: 0 })).docs;
  assert.equal((await list()).length, 0);
  assert.equal(saved().chats.length, 0);
  const read = async (id) =>
    (await device.call('v1/workflows/read', { ids: [id], events: { [id]: 0 } })).docs[0].body;
  async function question(mode) {
    const end = Date.now() + 60000;
    while (Date.now() < end) {
      const summary = (await list()).find((d) => d.kind === 'run' && d.mode === mode);
      if (summary?.questions) {
        const run = await read(summary.id);
        assert.equal(run.status, 'running');
        assert.equal(run.questions[0].status, 'pending');
        return { id: summary.id, run, summary };
      }
      const caller = saved().chats.find(
        (c) => c.messages[0].blocks[0].text === '[workflow-assignment]',
      );
      assert(!caller || caller.messages[1].status === 'running', 'Parent must remain waiting');
      await pause(150);
    }
    throw Error('Waiting for ' + mode + ' workflow');
  }
  let selected;
  await until((s) => {
    selected = s.provider;
    return s.ready && s.auth === 'ready' && s.models > 0 && !s.messages;
  }, 'Ready for the requesting conversation');
  if (selected !== 'codex') {
    await press('location-2');
    await press('agent-' + conn.id);
  }
  await until(
    (s) => s.provider === 'codex' && s.auth === 'ready' && s.models > 0 && !s.panel,
    'Use the isolated Codex CLI',
  );
  relay.fault = 'lose-workflow';
  await send('[workflow-assignment]');
  const ids = [];
  for (const [mode, engine] of [
    ['static', chromium],
    ['dynamic', webkit],
  ]) {
    const { id, run, summary } = await question(mode);
    ids.push(id);
    const dynamic = mode === 'dynamic';
    assert.equal(summary.background, !dynamic);
    assert.equal(run.createdBy.kind, 'agent');
    const caller = saved().chats.find((c) => c.id === run.createdBy.conversationId);
    assert.equal(caller.messages[1].status, 'running');
    assert.equal(
      run.questions[0].questions[0].question,
      dynamic ? 'Travel by train?' : 'Visit Museum today?',
    );
    await until(
      (s) => s.running && s.controls['active-flow-' + id],
      'Pending question appears in Active',
    );
    await shot('workflow-tools-parent-' + mode);
    async function answer({ name, press, until, shot }) {
      if (name !== 'desktop') await press('open-nav');
      await until((s) => s.controls['active-flow-' + id], 'Wait for the active request');
      await press('active-flow-' + id);
      await until(
        (s) => s.workflows?.questions === 1 && s.controls['flow-answer-0'],
        'Open the pending question',
      );
      if (name !== 'desktop' && dynamic) {
        await until(
          (s) => s.workflows?.chat && s.controls['close-workflow-chat'],
          'The orchestrator opens over the phone graph',
        );
        await shot('workflow-tools-orchestrator');
        await press('close-workflow-chat');
        await until(
          (s) => !s.workflows.chat && s.controls['flow-answer-0'],
          'The visible run now accepts the pending answer',
        );
      }
      await shot('workflow-tools-' + mode);
      await press('flow-answer-0');
      await press('flow-submit-answers-ready');
      await until(
        (s) =>
          s.workflows?.status === 'completed' &&
          s.workflows.answers === 1 &&
          !s.workflows.questions,
        'Workflow completes after answer',
        45000,
      );
      await shot('workflow-tools-' + mode + '-done');
      if (name === 'desktop') {
        await press('nav-agent');
        await until((s) => !s.workflows.visible && s.messages === 2, 'Return to the parent');
      }
    }
    if (
      process.argv.includes('--native-only') ||
      (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name())
    ) {
      await answer({ name: 'desktop', until, press, shot });
    } else {
      await workflowViewer(engine, relay, out, answer);
    }
    const done = await read(id);
    assert.deepEqual(done.questions[0].answers[0].values, [dynamic ? 'Train' : 'Today']);
    assert.equal(done.output, dynamic ? 'Train route saved' : 'Museum: Today');
    assert.equal(done.status, 'completed');
    assert.deepEqual(
      done.alerts.map((a) => a.kind),
      dynamic ? ['question', 'completed'] : ['question'],
    );
    await until((s) => !s.controls['active-flow-' + id], 'Completed entry leaves Active');
  }
  await until(
    (s) => !s.running && !s.saving && s.messages === 2 && s.outcome === 'complete',
    'Parent receives both results',
    35000,
  );
  const all = await list();
  assert.deepEqual(
    all
      .filter((d) => d.kind === 'run')
      .map((d) => d.id)
      .sort(),
    ids.sort(),
  );
  assert.equal(all.length, 3);
  const { chats } = saved();
  assert.equal(chats.length, 3);
  const owner = chats.find((c) => c.messages[0].blocks[0].text === '[workflow-assignment]');
  assert(
    owner.messages[1].blocks.some(
      (b) => b.type === 'markdown' && b.text === 'Museum: Today. Train route saved.',
    ),
  );
  await until(
    (s) =>
      s.controls['open-' + owner.id] &&
      chats.filter((c) => c.id !== owner.id).every((c) => !s.controls['open-' + c.id]),
    'Only the parent appears as a conversation',
  );
  await shot('workflow-tools-parent-complete');
  console.log(
    'Verified all six general workflow tools through the isolated Codex host, paired answers and two waits',
  );
}
