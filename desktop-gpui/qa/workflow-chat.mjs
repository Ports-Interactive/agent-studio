// Explicit private workspaces only. No account login, installed profile or
// production relay participates. Compare persisted documents, chats and UI.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from '../relay-client/tests/fixture.mjs';
import { travelChecklist } from './workflow-journey.mjs';

function codex(meta) {
  const account = meta.fleet.accounts.find((a) => a.provider === 'codex');
  return meta.fleet.connections.find((c) => c.accountId === account.id);
}

export async function worker({ relay, out, until, press, saved, shot, enter, input, profile }) {
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  const device = testDevice(relay);
  const conn = codex(saved().meta);
  if (process.argv.includes('--account-wait')) {
    const { accountWait } = await import('./workflow-account-wait.mjs');
    return accountWait({ relay, out, until, press, saved, shot, input, profile, device });
  }
  if (process.argv.includes('--drafts')) {
    const { drafts } = await import('./workflow-drafts.mjs');
    return drafts({ relay, out, until, saved, device, conn });
  }
  if (process.argv.includes('--agent-questions')) {
    const { agentQuestions } = await import('./workflow-agent-questions.mjs');
    return agentQuestions({ relay, out, until, press, saved, shot, enter, input, device, conn });
  }
  if (process.argv.includes('--operators')) {
    const { operators } = await import('./workflow-operators.mjs');
    return operators({ relay, until, press, saved, shot, device, conn });
  }
  if (process.argv.includes('--reviews')) {
    const { reviewRequests } = await import('./workflow-reviews.mjs');
    return reviewRequests({ relay, out, until, press, saved, shot, device, conn });
  }
  const body = travelChecklist();
  body.name = 'Brief for the trip';
  const [start, agent, , end] = body.graph.nodes;
  agent.type = 'agent';
  agent.title = 'Write a note';
  agent.config = {
    provider: 'codex',
    connectionId: conn.id,
    prompt: 'Write a travel note for {{input.city}}',
  };
  end.config.output = 'Here is the note. {{route.output}}';
  end.position = { x: 144, y: 320 };
  body.graph = {
    nodes: [start, agent, end],
    edges: [body.graph.edges[0], { ...body.graph.edges[1], target: end.id }],
  };
  const id = randomUUID();
  await device.call(
    'v1/workflows/' + id,
    { kind: 'definition', body, events: [], expected: null },
    'PUT',
  );
  await press('nav-workflow');
  await until(
    (s) => s.workflows?.count === 1 && s.controls['flow-item-0'],
    'Received the new definition',
    30000,
  );
  await press('flow-item-0');
  await until(
    (s) =>
      s.workflows?.editing &&
      s.workflows.steps === 3 &&
      !s.workflows.issues &&
      s.controls['flow-run'],
    'Worker definition ready',
  );
  await shot('worker-graph');
  await press('flow-run');
  await press('flow-confirm');
  await until(
    (s) =>
      s.workflows?.status === 'completed' &&
      s.workflows.activations === 3 &&
      !s.saving &&
      !s.running,
    'Finish host workflow',
    45000,
  );
  await shot('worker-output');
  const index = await device.call('v1/workflows/list', { since: 0 });
  const runs = index.docs.filter((d) => d.kind === 'run');
  assert.equal(runs.length, 1);
  const response = await device.call('v1/workflows/read', {
    ids: [runs[0].id],
    events: { [runs[0].id]: 0 },
  });
  const result = response.docs[0].body;
  assert.equal(result.status, 'completed');
  assert.deepEqual(
    result.activations.map((a) => a.nodeId),
    [start.id, agent.id, end.id],
  );
  assert.equal(result.output, 'Here is the note. Codex answer');
  assert.equal(result.activations[2].output.text, 'Here is the note. Codex answer');
  const chats = saved().chats;
  assert.equal(chats.length, 1);
  const [chat] = chats;
  const ref = result.activations[1].output.ref;
  assert.equal(ref.conversationId, chat.id);
  assert.equal(ref.messageId, chat.messages[1].id);
  const agentReply = chat.messages.find((m) => m.id === ref.messageId);
  assert.equal(
    agentReply.blocks
      .filter((b) => b.type === 'markdown')
      .map((b) => b.text)
      .join(''),
    'Codex answer',
  );
  assert.equal(chat.settings.connectionId, conn.id);
  assert.equal(chat.messages.length, 2);
  assert.equal(chat.messages[0].sentBy, 'workflow');
  assert(chat.messages[0].blocks[0].text.includes('São Paulo'));
  assert.equal(chat.messages[1].status, 'complete');
  assert(chat.messages[1].blocks.some((b) => b.type === 'markdown' && b.text === 'Codex answer'));
  await press('nav-agent');
  await until((s) => !s.workflows.visible && s.controls.Active, 'Return to conversations');
  await pause(250);
  await until(
    (s) => !s.workflows.visible && !s.controls['open-' + chat.id] && !s.messages,
    'Keep worker in its workflow',
  );
  console.log(
    'GPUI started one isolated CLI worker, saved both messages and delivered the answer to the next step',
    out,
  );
}

// Drive the coordinator using the same host tool and follow-up turn path as
// a real Codex session. Also read the final revision through another device.
export async function dynamic({ relay, out, until, press, send, saved, shot }) {
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  const device = testDevice(relay);
  const connection = codex(saved().meta);
  if (process.argv.includes('--pickers')) {
    const { pickers } = await import('./workflow-pickers.mjs');
    return pickers({ relay, out, until, press, send, saved, shot, device, conn: connection });
  }
  if (process.argv.includes('--tools-flow')) {
    const { tools } = await import('./workflow-tools.mjs');
    return tools({ relay, out, until, press, send, saved, shot, device, conn: connection });
  }
  await runMission({ until, press, send, saved, shot, device, connection, out });
  if (process.argv.includes('--overview')) {
    const { overview } = await import('./workflow-overview.mjs');
    await overview({ until, press, shot, device, relay, out });
  }
}

async function runMission({ until, press, send, saved, shot, device, connection, out, restart }) {
  await press('nav-workflow');
  await until(
    (s) => s.workflows?.scratch && s.controls['flow-kind-1'] && s.auth === 'ready',
    'Dynamic option',
  );
  await press('flow-kind-1');
  await press('location-2');
  await press('agent-' + connection.id);
  await until((s) => s.provider === 'codex' && s.models > 0 && !s.panel, 'Use synthetic Codex');
  await send('[orchestrate] Choose a route');
  await until(
    (s) =>
      s.workflows?.dynamic &&
      s.workflows.questions === 1 &&
      s.controls['flow-answer-0'] &&
      !s.running &&
      !s.saving,
    'Coordinator created a plan and asked about the route',
    45000,
  );
  await shot('workflow-dynamic-ask');
  await press('flow-answer-0');
  await press('flow-submit-answers-ready');
  await until(
    (s) =>
      s.workflows?.dynamic &&
      s.workflows.answers === 1 &&
      s.workflows.status === 'completed' &&
      !s.running &&
      !s.saving,
    'Coordinator received both the answer and the worker result',
    45000,
  );
  await shot('workflow-dynamic-completed');
  if (device) {
    const list = await device.call('v1/workflows/list', { since: 0 });
    const runs = list.docs.filter((d) => d.kind === 'run');
    assert.equal(runs.length, 1);
    const response = await device.call('v1/workflows/read', {
      ids: [runs[0].id],
      events: { [runs[0].id]: 0 },
    });
    const run = response.docs[0].body;
    assert.equal(run.mode, 'dynamic');
    assert.equal(run.status, 'completed');
    assert.deepEqual(run.questions[0].answers[0].values, ['Train']);
  }
  const { chats } = saved();
  assert.equal(chats.length, 2);
  const agent = chats.find((c) =>
    c.messages[0].blocks[0].text.includes('Prepare an itinerary by train'),
  );
  assert(agent);
  assert.equal(agent.messages[0].sentBy, 'workflow');
  assert.equal(agent.messages[1].status, 'complete');
  const parent = chats.find((c) => c.id !== agent.id);
  assert(parent.messages.length >= 6);
  assert(parent.messages.slice(2).some((m) => m.sentBy === 'workflow'));
  await press('nav-agent');
  await until((s) => !s.workflows.visible && s.controls.Active && !s.messages, 'Back to chat');
  assert(!chats.some((c) => Object.keys(c.settings).includes('mission')));
  await until(
    (s) => !chats.some((c) => s.controls['open-' + c.id]),
    'Both workflow chats stay out of Active',
  );
  if (restart) {
    await restart();
    await until(
      (s) => s.relay === 'Disconnected' && s.workflows?.count === 1 && !s.running,
      'Restore the local mission',
    );
    await press('nav-workflow');
    await press('flow-item-0');
    await until(
      (s) =>
        s.workflows?.dynamic &&
        s.workflows.status === 'completed' &&
        s.workflows.answers === 1 &&
        !s.running &&
        !s.saving &&
        !s.workflows.error,
      'Reopen the completed mission after restart without a relay',
    );
    const restored = saved().chats;
    assert.deepEqual(
      restored.map((c) => [c.id, c.messages.length]),
      chats.map((c) => [c.id, c.messages.length]),
    );
    await shot('workflow-offline-reopened');
    await press('close-workflow-chat');
    await until(
      (s) => !s.workflows.chat && s.controls['flow-worker-link-1-0'],
      'The completed graph links to its worker',
    );
    await press('flow-worker-link-1-0');
    await until(
      (s) =>
        s.workflows.chat &&
        s.controls['workflow-owned'] &&
        s.controls['workflow-home'] &&
        !s.controls.submit &&
        s.controls.model &&
        s.controls.effort &&
        s.messages === agent.messages.length,
      'Open a worker reached directly from its completed task',
    );
    await shot('workflow-offline-worker');
    await press('workflow-home');
    await until(
      (s) =>
        s.workflows.chat &&
        !s.controls['workflow-owned'] &&
        !s.controls['workflow-home'] &&
        s.controls['composer-text'] &&
        s.messages === parent.messages.length,
      'Return to the orchestrator',
    );
    await shot('workflow-offline-orchestrator');
  }
  console.log(
    'Dynamic plan, question, resumed driver, worker, completion and chat ownership passed',
    out ?? 'on this computer without a relay, including restart',
  );
}

export async function chats({ until, press, send, saved, shot, restart, input }) {
  if (process.argv.includes('--offline-run')) {
    await until(
      (s) => s.relay === 'Disconnected' && !s.panel && s.auth === 'ready',
      'Local accounts only',
    );
    return runMission({
      until,
      press,
      send,
      saved,
      shot,
      connection: codex(saved().meta),
      restart,
    });
  }
  if (process.argv.includes('--convert')) {
    const { convert } = await import('./workflow-convert.mjs');
    return convert({ until, press, send, saved, shot, restart, input });
  }
  await press('nav-workflow');
  await until(
    (s) =>
      s.workflows?.visible &&
      s.workflows.scratch &&
      s.controls['flow-kind-0'] &&
      s.auth === 'ready',
    'New workflow chat',
  );
  await press('flow-kind-0');
  await shot('workflow-new');
  let width;
  await until((s) => {
    width = s.controls['workflow-chat']?.[2];
    return width > 0 && s.controls['resize-workflow-chat'];
  }, 'Find the chat divider');
  await press('resize-workflow-chat');
  input('right');
  await until(
    (s) => s.controls['workflow-chat']?.[2] === width + 10 && !s.drag,
    'Resize the workflow chat by keyboard',
  );
  const connection = codex(saved().meta);
  await press('location-2');
  await press('agent-' + connection.id);
  await until((s) => s.provider === 'codex' && s.models > 0 && !s.panel, 'Use synthetic Codex');
  await send('[workflow]');
  await until(
    (s) =>
      s.workflows?.count === 1 &&
      !s.workflows.binding &&
      s.workflows.editing &&
      s.workflows.chat &&
      !s.saving &&
      !s.running &&
      s.messages === 2 &&
      s.outcome === 'complete',
    'Bind the assistant and answer the registered workflow_list call',
    35000,
  );
  const [chat] = saved().chats;
  assert.equal(chat.messages.length, 2);
  assert.equal(chat.settings.connectionId, connection.id);
  assert(chat.settings.instructions.toLowerCase().includes('workflow'));
  assert.equal(chat.messages[0].blocks[0].text, '[workflow]');
  assert.equal(chat.messages[0].sentBy, undefined);
  await shot('workflow-bound');
  await press('close-workflow-chat');
  await until(
    (s) => s.workflows?.editing && !s.workflows.chat && !s.controls.submit,
    'Close workflow assistant',
  );
  await press('nav-agent');
  await until(
    (s) =>
      !s.workflows.visible && s.controls.Active && !s.controls['open-' + chat.id] && !s.messages,
    'Assistant stays with the workflow',
  );
  await restart();
  await until((s) => s.workflows?.count === 1, 'Restore local workflow');
  assert.equal(saved().chats.length, 1);
  await press('nav-workflow');
  await until((s) => s.controls['workflow-chat']?.[2] === width + 10, 'Remember the chat width');
  await press('flow-item-0');
  await until(
    (s) => s.workflows?.editing && !s.workflows.chat && s.workflows.count === 1,
    'Restore definition in the native host',
  );
  await shot('workflow-reopen');
  console.log(
    'GPUI workflow assistant handoff, synthetic CLI workflow_list, chat ownership and restart passed',
  );
}
