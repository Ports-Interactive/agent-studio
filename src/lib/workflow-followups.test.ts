import { describe, expect, it } from 'vitest';
import { staticRun } from './workflow-engine';
import {
  keyedChatId,
  newNode,
  summarize,
  type NodeType,
  type WorkflowDefinition,
  type WorkflowNode,
} from './workflow-model';
import { testHost } from './workflow-test-host';
import { activationStatus, staticTimeline } from './workflow-view';

/**
 * What workflows need to follow things up over many runs: a chat kept per
 * value of a key, which stays the workflow's, Command steps, and what Watch triggers and webhooks
 * hand their runs.
 */

/** A workflow from steps given as [key, type, config] and connections as [from, to, port]. */
function workflow(
  steps: [string, NodeType, Record<string, unknown>?, Partial<WorkflowNode>?][],
  links: [string, string, string?][],
): WorkflowDefinition {
  return {
    name: 'Reviews',
    description: '',
    graph: {
      nodes: steps.map(([key, type, config = {}, extra = {}]) => ({
        ...newNode(type, { x: 0, y: 0 }, []),
        id: key,
        key,
        title: key,
        config,
        ...extra,
      })),
      edges: links.map(([source, target, port = 'out'], i) => ({
        id: `e${i}`,
        source,
        target,
        sourcePort: port,
      })),
    },
    runsOn: '',
    elsewhere: true,
    createdAt: 'now',
    updatedAt: 'now',
    createdBy: { kind: 'user' },
    updatedBy: { kind: 'user' },
  };
}
const definitionId = '33333333-3333-4333-8333-333333333333';
/** A run of `definition` as a Watch trigger starts it for one item. */
function watched(
  t: ReturnType<typeof testHost>,
  definition: WorkflowDefinition,
  item: Record<string, unknown>,
  previous = '',
) {
  return staticRun(
    definitionId,
    definition,
    1,
    {},
    { preferred: t.environmentId, elsewhere: true },
    { kind: 'trigger', nodeId: 'start', trigger: 'watch' },
    t.now(),
    {
      nodeId: 'start',
      kind: 'watch',
      text: JSON.stringify(item),
      payload: item,
      key: String(item.url),
      previous,
    },
  );
}

describe('a chat kept per key', () => {
  const reviews = workflow(
    [
      ['start', 'start', { trigger: 'watch', watch: { script: 'gh pr list' } }],
      [
        'review',
        'agent',
        {
          prompt: 'Review {{trigger.json.url}}, before: {{trigger.previous}}.',
          chatKey: '{{trigger.id}}',
          title: '{{trigger.json.title}}',
        },
      ],
    ],
    [['start', 'review']],
  );

  it('continues in a later run the chat an earlier run kept for the same value', async () => {
    const t = testHost();
    const first = await t.driver(watched(t, reviews, { url: 'pr/1', title: 'Fix it' }));
    await first.tick();
    expect(t.started).toHaveLength(1);
    // The chat's id comes from the workflow, the step and the value, so every run finds it.
    expect(t.started[0].id).toBe(await keyedChatId(definitionId, 'review', 'pr/1'));
    expect(t.started[0].text).toBe('Review pr/1, before: .');
    expect(t.started[0].title).toBe('Reviews · Fix it');
    t.answer(t.started[0].id, 'Reviewed.');
    await first.tick();
    expect(first.run.status).toBe('completed');

    const second = await t.driver(
      watched(t, reviews, { url: 'pr/1', title: 'Fix it' }, 'abc 2026-11-24'),
    );
    await second.tick();
    // No new chat: the same chat hears the follow-up, and belongs to this run too.
    expect(t.started).toHaveLength(1);
    expect(t.sent).toEqual([
      { conversationId: t.started[0].id, text: 'Review pr/1, before: abc 2026-11-24.' },
    ]);
    expect(second.run.agents.map((a) => a.conversationId)).toEqual([t.started[0].id]);
    t.answer(t.started[0].id, 'Looked again.');
    await second.tick();
    expect(second.run.status).toBe('completed');
    expect(second.run.activations.find((a) => a.nodeId === 'review')?.output?.ref).toBeDefined();

    // Another value has a chat of its own.
    const third = await t.driver(watched(t, reviews, { url: 'pr/2', title: 'Other' }));
    await third.tick();
    expect(t.started).toHaveLength(2);
    expect(t.started[1].id).toBe(await keyedChatId(definitionId, 'review', 'pr/2'));
  });

  it('waits for the chat while its reply runs', async () => {
    const t = testHost();
    const first = await t.driver(watched(t, reviews, { url: 'pr/1', title: 'Fix it' }));
    await first.tick();
    const second = await t.driver(watched(t, reviews, { url: 'pr/1', title: 'Fix it' }, 'x'));
    await second.tick();
    expect(second.run.activations.find((a) => a.nodeId === 'review')).toMatchObject({
      status: 'waiting',
      waitFor: 'chat',
    });
    expect(t.sent).toEqual([]);
  });
});

describe('a kept chat of a step that names no account', () => {
  // Requested 2026-12-03: a pull request's chat stayed on its account while that account needed
  // sign-in or had used its limit up, though another could answer.
  const reviews = workflow(
    [
      ['start', 'start', { trigger: 'watch', watch: { script: 'gh pr list' } }],
      ['review', 'agent', { prompt: 'Review {{trigger.json.url}}.', chatKey: '{{trigger.id}}' }],
      ['post', 'message', { target: 'step', step: 'review', text: 'Post it.', wait: true }],
    ],
    [
      ['start', 'review'],
      ['review', 'post'],
    ],
  );
  const used = (t: ReturnType<typeof testHost>) => ({
    provider: 'claude' as const,
    checkedAt: t.now() / 1000,
    windows: [
      {
        id: '5h',
        label: '5-hour',
        usedPercent: 100,
        resetsAt: (t.now() + 3_600_000) / 1000,
        windowMinutes: 300,
        model: null,
        bucket: 'claude',
      },
    ],
    context: null,
    detail: '',
  });
  /** The first pull request's chat, kept on the first account by a run that ended. */
  async function kept(t: ReturnType<typeof testHost>) {
    const first = await t.driver(watched(t, reviews, { url: 'pr/1' }));
    await first.tick();
    const id = t.started[0].id;
    expect(t.conversations.get(id)!.settings.connectionId).toBe(t.connections[0]);
    t.answer(id, 'Reviewed.');
    await first.tick();
    t.answer(id, 'Posted.');
    await first.tick();
    expect(first.run.status).toBe('completed');
    t.sent.length = 0;
    return id;
  }

  it('moves to another account when its own needs sign-in', async () => {
    const t = testHost();
    const id = await kept(t);
    t.signedOut.add(t.connections[0]);
    const second = await t.driver(watched(t, reviews, { url: 'pr/1' }, 'v2'));
    await second.tick();
    expect(t.switched).toEqual([{ conversationId: id, connectionId: t.connections[1] }]);
    expect(t.sent).toEqual([{ conversationId: id, text: 'Review pr/1.' }]);
    expect(second.run.agents[0].connectionId).toBe(t.connections[1]);
    expect(second.recent().map((e) => [e.kind, e.text])).toContainEqual([
      'account',
      'review continues on Home',
    ]);
  });

  it('moves to another account with room when its own used a limit up', async () => {
    const t = testHost();
    const id = await kept(t);
    t.usage.set(t.connections[0], used(t));
    const second = await t.driver(watched(t, reviews, { url: 'pr/1' }, 'v2'));
    await second.tick();
    expect(t.switched).toEqual([{ conversationId: id, connectionId: t.connections[1] }]);
    expect(t.sent).toEqual([{ conversationId: id, text: 'Review pr/1.' }]);
  });

  it('keeps its account while no other can answer, and moves once one can', async () => {
    const t = testHost();
    const id = await kept(t);
    t.signedOut.add(t.connections[0]);
    t.usage.set(t.connections[1], used(t));
    const second = await t.driver(watched(t, reviews, { url: 'pr/1' }, 'v2'));
    await second.tick();
    expect(t.switched).toEqual([]);
    expect(second.run.activations.find((a) => a.nodeId === 'review')).toMatchObject({
      status: 'waiting',
      waitFor: 'ready',
      wait: 'Its account needs sign-in',
    });
    t.usage.delete(t.connections[1]);
    t.advance(30_001);
    await second.tick();
    expect(t.switched).toEqual([{ conversationId: id, connectionId: t.connections[1] }]);
    expect(t.sent).toEqual([{ conversationId: id, text: 'Review pr/1.' }]);
  });

  it('looks again while it waits for its own limit to reset', async () => {
    const t = testHost();
    const id = await kept(t);
    t.usage.set(t.connections[0], used(t));
    t.usage.set(t.connections[1], used(t));
    const second = await t.driver(watched(t, reviews, { url: 'pr/1' }, 'v2'));
    await second.tick();
    const review = () => second.run.activations.find((a) => a.nodeId === 'review');
    expect(review()).toMatchObject({ status: 'waiting', waitFor: 'usage' });
    expect(Date.parse(review()!.waitUntil!)).toBe(t.now() + 5 * 60_000);
    // The other account's limit reset before its own.
    t.usage.delete(t.connections[1]);
    t.advance(5 * 60_000 + 1);
    await second.tick();
    expect(t.switched).toEqual([{ conversationId: id, connectionId: t.connections[1] }]);
    expect(t.sent).toEqual([{ conversationId: id, text: 'Review pr/1.' }]);
  });

  it('goes on at once on another account when a reply reaches a limit', async () => {
    const t = testHost();
    const first = await t.driver(watched(t, reviews, { url: 'pr/1' }));
    await first.tick();
    const id = t.started[0].id;
    t.answer(id, '', 'error', { error: "You've hit your session limit" });
    await first.tick();
    expect(t.switched).toEqual([{ conversationId: id, connectionId: t.connections[1] }]);
    expect(t.sent).toHaveLength(1);
    expect(t.sent[0].conversationId).toBe(id);
    expect(t.sent[0].text).toMatch(/^Your previous reply was interrupted[\s\S]*Review pr\/1\.$/);
    expect(first.run.agents[0]).toMatchObject({
      connectionId: t.connections[1],
      status: 'running',
    });
  });

  it('moves for a Message step to its chat too', async () => {
    const t = testHost();
    const first = await t.driver(watched(t, reviews, { url: 'pr/1' }));
    await first.tick();
    const id = t.started[0].id;
    t.answer(id, 'Reviewed.');
    t.signedOut.add(t.connections[0]);
    await first.tick();
    expect(t.switched).toEqual([{ conversationId: id, connectionId: t.connections[1] }]);
    const workflow = first.run.definition!.id;
    expect(t.sent).toEqual([{ conversationId: id, text: 'Post it.', workflow }]);
  });

  it('keeps the account a step names', async () => {
    const t = testHost();
    const named = structuredClone(reviews);
    named.graph.nodes[1].config.connectionId = t.connections[0];
    const first = await t.driver(watched(t, named, { url: 'pr/1' }));
    await first.tick();
    const id = t.started[0].id;
    t.answer(id, 'Reviewed.');
    await first.tick();
    t.answer(id, 'Posted.');
    await first.tick();
    t.sent.length = 0;
    t.signedOut.add(t.connections[0]);
    const second = await t.driver(watched(t, named, { url: 'pr/1' }, 'v2'));
    await second.tick();
    expect(t.switched).toEqual([]);
    expect(t.sent).toEqual([]);
    expect(second.run.activations.find((a) => a.nodeId === 'review')).toMatchObject({
      status: 'waiting',
      waitFor: 'ready',
    });
  });
});

describe('a chat a step kept yours', () => {
  // Requested 2026-12-01: every chat a workflow starts stays under it, and your chats are only
  // those you started. `yours`, which listed an Agent step's chat with yours, is gone.
  const asked = (t: ReturnType<typeof testHost>, id: string) => {
    const reply = t.conversations.get(id)!.messages.at(-1)!;
    reply.questions = [
      {
        id: crypto.randomUUID(),
        revision: 1,
        status: 'pending',
        questions: [
          { id: 'q', header: '', question: 'Which branch?', options: [], multiSelect: false },
        ],
      } as never,
    ];
  };
  const summary = (driver: { id: string; run: unknown }) =>
    summarize({
      id: driver.id,
      kind: 'run',
      revision: 1,
      updatedAt: 'now',
      body: driver.run as Record<string, unknown>,
    });

  it('belongs to its run now, a step saved with it included, and the run alerts for it', async () => {
    const t = testHost();
    const definition = workflow(
      [
        ['start', 'start'],
        ['review', 'agent', { prompt: 'Review it.', yours: true }],
      ],
      [['start', 'review']],
    );
    const run = staticRun(
      definitionId,
      definition,
      1,
      {},
      { preferred: t.environmentId, elsewhere: true },
      { kind: 'user' },
      t.now(),
    );
    const driver = await t.driver(run);
    await driver.tick();
    expect(t.started[0]).not.toHaveProperty('yours');
    expect(driver.run.agents[0].external).toBeUndefined();
    expect(summary(driver)).toMatchObject({ conversations: [t.started[0].id], listed: [] });
    // What it asks you, the run asks, under the workflow.
    asked(t, t.started[0].id);
    await driver.tick();
    expect(driver.run.agents[0].asking).toBe('Which branch?');
    expect(driver.run.alerts.filter((a) => a.kind === 'question').map((a) => a.text)).toEqual([
      'review: Which branch?',
    ]);
  });

  it('belongs to its run also as a run before then recorded it, and joins later runs as theirs', async () => {
    const t = testHost();
    const definition = workflow(
      [
        ['start', 'start', { trigger: 'watch', watch: { script: 'gh pr list' } }],
        ['review', 'agent', { prompt: 'Review {{trigger.json.url}}.', chatKey: '{{trigger.id}}' }],
      ],
      [['start', 'review']],
    );
    const first = await t.driver(watched(t, definition, { url: 'pr/1' }));
    await first.tick();
    // As a run of an earlier release recorded it.
    first.run.agents[0].external = true;
    expect(summary(first)).toMatchObject({ conversations: [t.started[0].id], listed: [] });
    asked(t, t.started[0].id);
    await first.tick();
    expect(first.run.alerts.filter((a) => a.kind === 'question')).toHaveLength(1);
    t.answer(t.started[0].id, 'Reviewed.');
    await first.tick();
    const second = await t.driver(watched(t, definition, { url: 'pr/1' }, 'v1'));
    await second.tick();
    expect(t.sent.map((s) => s.conversationId)).toEqual([t.started[0].id]);
    expect(second.run.agents[0].external).toBeUndefined();
    // A chat of yours a dynamic workflow writes to stays yours.
    expect(
      summarize({
        id: crypto.randomUUID(),
        kind: 'run',
        revision: 1,
        updatedAt: 'now',
        body: {
          mode: 'dynamic',
          agents: [{ conversationId: t.started[0].id, external: true }],
        },
      }),
    ).toMatchObject({ conversations: [], listed: [t.started[0].id] });
  });
});

describe('Command steps', () => {
  const commands = workflow(
    [
      ['start', 'start', { inputs: [{ name: 'repo', default: 'me/app' }] }],
      [
        'list',
        'command',
        {
          shell: 'bash',
          script: 'gh pr list --repo "$PARAM_REPO" --json url',
          params: { repo: '{{input.repo}}' },
          timeout: 60,
        },
      ],
      ['end', 'end', { output: 'First: {{list.json.0.url}}' }],
    ],
    [
      ['start', 'list'],
      ['list', 'end'],
    ],
  );
  const begin = async () => {
    const t = testHost();
    const driver = await t.driver(
      staticRun(
        definitionId,
        commands,
        1,
        {},
        { preferred: t.environmentId, elsewhere: true },
        { kind: 'user' },
        t.now(),
      ),
    );
    await driver.tick();
    const [job, started] = [...t.commands.entries()][0];
    return { t, driver, job, started };
  };

  it('run a script as written, with values as variables, and hand on its output', async () => {
    const { t, driver, job, started } = await begin();
    // The script is never a template: values reach it only as PARAM_ variables.
    expect(started.spec).toEqual({
      owner: driver.id,
      environmentId: t.environmentId,
      folder: '',
      shell: 'bash',
      script: 'gh pr list --repo "$PARAM_REPO" --json url',
      params: { repo: 'me/app' },
      timeout: 60,
    });
    expect(driver.run.activations.find((a) => a.nodeId === 'list')).toMatchObject({
      status: 'running',
      job: { environmentId: t.environmentId, id: job },
    });
    // It goes on while the job runs.
    await driver.tick();
    expect(driver.run.status).toBe('running');
    t.endCommand(job, { stdout: '[{"url":"https://x/pr/7"}]\n' });
    await driver.tick();
    expect(driver.run.status).toBe('completed');
    expect(driver.run.output).toBe('First: https://x/pr/7');
  });

  it('say what they wait for at their computer’s reservations gate', async () => {
    const { t, driver, job } = await begin();
    const list = () => driver.run.activations.find((a) => a.nodeId === 'list')!;
    t.holdCommand(job, 'computer');
    await driver.tick();
    // It still runs: the computer starts it once the measurement holding it ends.
    expect(list()).toMatchObject({ status: 'running', wait: 'Waiting for the computer' });
    expect(driver.run.detail).toBe('list: Waiting for the computer');
    expect(activationStatus(list())).toBe('waiting');
    expect(staticTimeline(driver.run, []).find((e) => e.card === 'list')).toMatchObject({
      status: 'waiting',
      detail: 'Waiting for the computer',
    });
    t.holdCommand(job, 'build');
    await driver.tick();
    expect(list().wait).toBe('Waiting for a build slot');
    t.holdCommand(job, 'room');
    await driver.tick();
    expect(list().wait).toBe('Waiting for room to run');
    t.holdCommand(job);
    await driver.tick();
    expect(list().wait).toBeUndefined();
    expect(activationStatus(list())).toBe('running');
    expect(driver.run.detail).toBe('list running');
    t.endCommand(job, { stdout: '[{"url":"https://x/pr/8"}]\n' });
    await driver.tick();
    expect(driver.run.output).toBe('First: https://x/pr/8');
  });

  it('fail with what the command printed to stderr', async () => {
    const { t, driver, job } = await begin();
    t.endCommand(job, { exitCode: 4, stderr: 'gh: not signed in\n' });
    await driver.tick();
    expect(driver.run.status).toBe('failed');
    expect(driver.run.detail).toBe('list failed: gh: not signed in');
  });

  it('run again when their computer’s app ended them, and stop with the run', async () => {
    const { t, driver, job } = await begin();
    t.endCommand(job, { exitCode: null, interrupted: true });
    await driver.tick();
    const again = [...t.commands.keys()].find((id) => id !== job)!;
    expect(again).toBeDefined();
    expect(driver.run.activations.find((a) => a.nodeId === 'list')?.job?.id).toBe(again);
    await driver.stop('Stopped');
    expect(t.stoppedCommands).toEqual([again]);
  });

  it('run again when their computer no longer keeps the job', async () => {
    const { t, driver, job } = await begin();
    t.commands.delete(job);
    await driver.tick();
    expect(t.commands.size).toBe(1);
    expect([...t.commands.keys()][0]).not.toBe(job);
  });

  it('wait for their computer while it is offline', async () => {
    const t = testHost();
    t.offline.add(t.environmentId);
    const driver = await t.driver(
      staticRun(
        definitionId,
        commands,
        1,
        {},
        { preferred: t.environmentId, elsewhere: true },
        { kind: 'user' },
        t.now(),
      ),
    );
    await driver.tick();
    expect(t.commands.size).toBe(0);
    expect(driver.run.activations.find((a) => a.nodeId === 'list')).toMatchObject({
      status: 'waiting',
      waitFor: 'ready',
      wait: 'Waiting for Desktop',
    });
  });
});

describe('what triggers hand their runs', () => {
  it('names a watched item, its version before, a webhook’s headers and a chat by value', async () => {
    const t = testHost();
    const chat = crypto.randomUUID();
    t.conversations.set(chat, {
      id: chat,
      title: 'Earlier',
      settings: { provider: 'claude', model: '', reasoning: '' },
      createdAt: 'now',
      updatedAt: 'now',
      messages: [],
    } as never);
    const definition = workflow(
      [
        ['start', 'start', { trigger: 'webhook' }],
        [
          'note',
          'message',
          {
            target: 'chat',
            conversationId: '{{trigger.json.conversationId}}',
            text: '{{trigger.headers.x-github-event}} {{trigger.id}}|{{trigger.previous}}',
            wait: false,
          },
        ],
      ],
      [['start', 'note']],
    );
    const run = staticRun(
      definitionId,
      definition,
      1,
      {},
      { preferred: t.environmentId, elsewhere: true },
      { kind: 'trigger', nodeId: 'start', trigger: 'webhook' },
      t.now(),
      {
        nodeId: 'start',
        kind: 'webhook',
        payload: { conversationId: chat },
        key: 'item',
        previous: 'before',
        headers: { 'x-github-event': 'pull_request' },
      },
    );
    expect(run.trigger).toMatchObject({
      key: 'item',
      previous: 'before',
      headers: { 'x-github-event': 'pull_request' },
    });
    const driver = await t.driver(run);
    await driver.tick();
    expect(t.sent).toEqual([
      { conversationId: chat, text: 'pull_request item|before', workflow: definitionId },
    ]);
    expect(driver.run.status).toBe('completed');
  });
});
