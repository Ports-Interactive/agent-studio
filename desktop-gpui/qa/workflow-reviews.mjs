// For --workflow-worker --reviews only. A fresh private desktop receives typed
// synthetic Watch arrivals over a local 1.x relay and uses its isolated Codex CLI.
// No command or GitHub instruction goes into this relay or to the CLI.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { originalReviews } from '../workflow-engine/tests/preset.mjs';
import { workflowViewer } from './workflow-journey.mjs';
import { runSchema, keyedChatId } from '../../src/lib/workflow-model.ts';

function fixture(conn, now) {
  const def = originalReviews(undefined, now, 'UTC');
  def.automatic = false;
  def.runsOn = conn.environmentId;
  def.elsewhere = false;
  const [start, review, , , post] = def.graph.nodes;
  start.config.watch.script = "printf '[]'";
  review.config.provider = 'codex';
  review.config.connectionId = conn.id;
  review.config.prompt =
    'Draft for {{trigger.id}}. Before: {{trigger.previous}}. Now: {{trigger.json.head}}.';
  post.config.text = 'Record the approved draft in this simulation.';
  assert.doesNotMatch(JSON.stringify(def), /\bgh\b/i);
  return def;
}

function watched(id, def, previous, version, now) {
  const [start] = def.graph.nodes;
  const key = 'example/pull/12';
  const payload = {
    url: key,
    number: 12,
    repository: 'org/repo',
    title: 'Tidy',
    author: 'Sam',
    head: version,
    version,
  };
  return runSchema.parse({
    mode: 'static',
    title: def.name,
    status: 'running',
    createdAt: now,
    updatedAt: now,
    startedAt: now,
    createdBy: { kind: 'trigger', nodeId: start.id, trigger: 'watch' },
    driver: { preferred: def.runsOn, elsewhere: false },
    definition: { id, revision: 1, name: def.name },
    trigger: {
      nodeId: start.id,
      kind: 'watch',
      text: JSON.stringify(payload),
      payload,
      key,
      previous,
    },
    graph: def.graph,
    activations: [
      {
        id: randomUUID(),
        revision: 1,
        nodeId: start.id,
        scope: '',
        status: 'queued',
        attempts: 0,
        createdAt: now,
      },
    ],
  });
}

async function waitFor(device, id, waitForStatus) {
  const end = Date.now() + 60_000;
  do {
    const { docs } = await device.call('v1/workflows/read', { ids: [id], events: { [id]: 0 } });
    const run = docs[0]?.body;
    assert.notEqual(run?.status, 'failed');
    if (run && waitForStatus(run)) return run;
    await pause(125);
  } while (Date.now() < end);
  throw Error('Waiting for a committed review transition');
}

async function choose({ name, until, press, shot }, id, post) {
  if (name !== 'desktop') await press('open-nav');
  await until((s) => s.controls['active-flow-' + id], 'Active review request', 45000);
  await press('active-flow-' + id);
  const waiting = (s) =>
    s.workflows?.questions === 1 &&
    s.workflows?.answers === 0 &&
    !s.workflows.error &&
    s.controls['flow-approve'] &&
    s.controls['flow-reject'];
  await until(waiting, 'Post and Skip controls', 45000);
  await shot('review-consent');
  if (name !== 'chromium') {
    await press('flow-pause');
    await until(
      (s) =>
        waiting(s) &&
        s.workflows.status === 'paused' &&
        s.controls['flow-resume'] &&
        !s.workflows.pending,
      'Pause while awaiting consent',
    );
    await shot('review-paused');
    await press('flow-resume');
    await until(
      (s) => waiting(s) && s.workflows.status === 'running' && !s.workflows.pending,
      'Resume without choosing a branch',
    );
  }
  await press(post ? 'flow-approve' : 'flow-reject');
  await until(
    (s) =>
      s.workflows?.status === 'completed' &&
      s.workflows.questions === 0 &&
      s.workflows.answers === 1 &&
      s.workflows.activations === (post ? 5 : 4) &&
      !s.workflows.error,
    'Follow the chosen review branch',
    45000,
  );
  await shot(post ? 'review-posted' : 'review-skipped');
  if (name === 'desktop') await press('nav-agent');
}

export async function reviewRequests({ relay, out, until, press, shot, saved, device, conn }) {
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  assert.equal((await device.call('v1/workflows/list', { since: 0 })).docs.length, 0);
  assert.equal(saved().chats.length, 0);
  const observed = relay.observeMethods();
  const definition = randomUUID();
  const def = fixture(conn, new Date().toISOString());
  const chatId = await keyedChatId(definition, def.graph.nodes[1].id, 'example/pull/12');
  const put = (id, kind, body) =>
    device.call('v1/workflows/' + id, { kind, body, events: [], expected: null }, 'PUT');
  await put(definition, 'definition', def);
  let expected = [],
    previous = '';
  for (const engine of [null, chromium, webkit]) {
    if (
      engine &&
      (process.argv.includes('--native-only') ||
        (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()))
    )
      continue;
    const id = randomUUID();
    const name = engine?.name() ?? 'desktop';
    const version = 'synthetic-' + name;
    const post = engine !== chromium;
    const run = watched(definition, def, previous, version, new Date().toISOString());
    await put(id, 'run', run);
    const pending = await waitFor(device, id, (r) =>
      r.questions.some((q) => q.status === 'pending'),
    );
    assert.equal(pending.agents.length, 1);
    assert.equal(pending.agents[0].conversationId, chatId);
    assert.equal(pending.agents[0].connectionId, conn.id);
    assert.equal(pending.questions[0].questions[0].question, 'Post your review of org/repo #12?');
    assert.equal(pending.activations.length, 4);
    assert.equal(pending.alerts[0].kind, 'question');
    expected.push('Draft for example/pull/12. Before: ' + previous + '. Now: ' + version + '.');
    assert.equal(saved().chats[0].messages.length, expected.length * 2);
    if (engine) await workflowViewer(engine, relay, out, (ui) => choose(ui, id, post));
    else await choose({ name, until, press, shot }, id, post);
    const result = await waitFor(device, id, (r) => r.status === 'completed');
    assert.deepEqual(result.questions[0].answers[0].values, [post ? 'Post' : 'Skip']);
    assert.equal(result.activations[3].output.port, post ? 'approved' : 'rejected');
    if (post) expected.push(def.graph.nodes[4].config.text);
    await until((s) => !s.saving && !s.running, 'Finish the review turn');
    const { chats } = saved();
    assert.equal(chats.length, 1);
    const [chat] = chats;
    assert.equal(chat.id, chatId);
    assert.deepEqual(
      chat.messages.filter((m) => m.role === 'user').map((m) => [m.sentBy, m.blocks[0].text]),
      expected.map((text) => ['workflow', text]),
    );
    assert.equal(chat.messages.length, expected.length * 2);
    assert(
      chat.messages
        .filter((m) => m.role === 'assistant')
        .every(
          (m) =>
            m.status === 'complete' &&
            m.settings.connectionId === conn.id &&
            m.blocks.some((b) => b.text === 'Codex answer'),
        ),
    );
    const ref = result.activations[1].output.ref;
    assert.equal(ref.conversationId, chatId);
    assert.equal(ref.messageId, chat.messages.at(post ? -3 : -1).id);
    if (post) assert.equal(result.activations[4].output.ref.messageId, chat.messages.at(-1).id);
    else assert.equal(result.activations.length, 4);
    // Viewer startup can discover providers. Check every actual job,
    // including requests from WebKit's worker, against a read-only list.
    assert.equal(relay.counts.get('POST /v1/jobs') ?? 0, observed.length);
    for (const method of observed) assert(['models', 'usage'].includes(method), method);
    previous = version;
    console.log(
      name,
      'verified follow-up',
      post ? 'Post' : 'Skip',
      chat.messages.length,
      'messages, read-only jobs',
      [...new Set(observed)].join(', ') || 'none',
    );
  }
}
