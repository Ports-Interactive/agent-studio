// Opt-in: drives workflows made at random and asks the workflow rules things made at random, for the
// app's port of the engine and its rules to be compared with (scripts/workflow-cases.mjs, which names
// the file in WORKFLOW_CASES, and src-tauri/core/src/workflows/differential_tests.rs). WORKFLOW_SEEDS
// says how many, from WORKFLOW_SEED on.
import { test } from 'vitest';
import { balancedAccount } from './account-balance';
import type { Message } from './domain';
import { markdownText } from './notifications';
import type { UsageSnapshot } from './usage';
import { arrangeSteps } from './workflow-layout';
import { mergeRun } from './workflow-merge';
import { missionCall, tickMission, type MissionTool } from './workflow-mission';
import {
  clockTime,
  graphIssues,
  nodeSchema,
  nodeTypeIds,
  readDefinition,
  readRun,
  summarize,
  withinHours,
  type NodeType,
  type WorkflowDefinition,
  type WorkflowNode,
  type WorkflowRun,
} from './workflow-model';
import { newMission, staticRun, untilTime, type RunDriver } from './workflow-engine';
import { latestSlot } from './workflow-schedule';
import { conditionHolds, loopItems, replyJson, valueText } from './workflow-templates';
import { testHost } from './workflow-test-host';
import { stableText, watchChanges, watchItems } from './workflow-watch';

const seeds = process.env.WORKFLOW_CASES ? Number(process.env.WORKFLOW_SEEDS ?? 300) : 0;
const firstSeed = Number(process.env.WORKFLOW_SEED ?? 1);

/** Numbers made at random from a seed, the same each time (mulberry32). */
function random(seed: number) {
  const next = () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const below = (count: number) => Math.floor(next() * count);
  return {
    next,
    below,
    chance: (share: number) => next() < share,
    pick: <T>(items: readonly T[]): T => items[below(items.length)],
  };
}
type Random = ReturnType<typeof random>;

const words = ['swords', 'Approved', 'fix it', '42', 'yes', '', ' 7 ', 'no', '3,200', 'ünïcode ✓'];
// The app writes an object's fields by their names' order, so the objects here have them so.
const jsonTexts = [
  '{"count": 2, "files": ["a", "b"]}',
  '[1, {"name": "x"}, null]',
  'Here it is:\n```json\n{"items": [3, 2.5], "ok": true}\n```\nDone.',
  'I found {"deep": {"a": [1, 2]}, "id": "q"} there.',
  '- one\n- two\r\n3) three',
  'plain text\n\nsecond line',
  '{"broken": ',
  '"quoted"',
  '1e21',
];
const texts = [...words, ...jsonTexts];

// ---- Static runs --------------------------------------------------------------------------------

/** A workflow made at random: a spine of steps, with branches, loops back and error ports. */
function workflow(r: Random, t: ReturnType<typeof testHost>): WorkflowDefinition {
  const count = 2 + r.below(9);
  const kinds: NodeType[] = nodeTypeIds.filter((type) => type !== 'start');
  const keys = ['start', ...Array.from({ length: count }, (_, i) => `s${i}`)];
  const path = () =>
    r.pick([
      'input.topic',
      'input',
      'previous.output',
      'previous.json',
      'previous.json.files',
      'previous.chat',
      'item',
      'item.name',
      'index',
      'trigger.output',
      'trigger.json',
      'trigger.json.name',
      'trigger.id',
      'trigger.previous',
      'trigger.kind',
      'trigger.headers.x-event',
      'run.title',
      'run.id',
      'now',
      'nobody.output',
      `${r.pick(keys)}.output`,
      `${r.pick(keys)}.json`,
      `${r.pick(keys)}.json.count`,
      `${r.pick(keys)}.json.items.-1`,
      `${r.pick(keys)}.chat`,
      `${r.pick(keys)}.run`,
      `${r.pick(keys)}`,
    ]);
  const template = () =>
    r.chance(0.4)
      ? r.pick(texts)
      : r.chance(0.5)
        ? `{{${path()}}}`
        : `${r.pick(words)} {{ ${path()} }}, {{${path()}}}.`;
  const account = () => (r.chance(0.7) ? '' : r.chance(0.5) ? 'workflow' : r.pick(t.connections));
  const place = () =>
    r.chance(0.6)
      ? {}
      : {
          location: { computerId: t.computerId, environmentId: t.environmentId, path: 'C:\\game' },
        };
  const configs: Partial<Record<NodeType, () => Record<string, unknown>>> = {
    agent: () => ({
      prompt: template(),
      title: r.chance(0.3) ? template() : '',
      json: r.chance(0.3),
      schema: r.chance(0.2) ? '{"type":"object"}' : '',
      chat: r.pick(['continue', 'new']),
      chatKey: r.chance(0.2) ? template() : '',
      connectionId: account(),
      provider: r.pick(['claude', 'claude', 'codex']),
      persistent: r.chance(0.2),
      ...place(),
    }),
    message: () => ({
      target: r.chance(0.8) ? 'step' : 'chat',
      step: r.pick(keys),
      conversationId: template(),
      text: template(),
      mode: r.pick(['next', 'steer']),
      wait: r.chance(0.7),
    }),
    read: () => ({
      target: 'step',
      step: r.pick(keys),
      what: r.pick(['reply', 'messages', 'chat']),
      count: 1 + r.below(3),
    }),
    condition: () => ({
      left: template(),
      op: r.pick(['contains', 'notContains', 'equals', 'matches', 'greater', 'empty', 'true']),
      right: r.pick(['', 'a', 'approved', '^\\w+$', '10', '(']),
      ignoreCase: r.chance(0.7),
    }),
    loop: () => ({ items: template(), parallel: r.chance(0.5) }),
    wait: () => ({
      mode: r.pick(['for', 'until']),
      amount: r.pick([0, 1, 2.5]),
      unit: r.pick(['seconds', 'minutes', 'hours', 'days']),
      until: r.pick(['14:30', '2026-10-16T13:00:00Z', 'soon', '2026-10-01']),
    }),
    ask: () => ({
      header: template(),
      question: template() || 'Go on?',
      choices: r.chance(0.5) ? ['Yes', ' ', 'No'] : [],
      multiple: r.chance(0.3),
    }),
    confirm: () => ({ question: 'Post it?', approve: r.pick(['', 'Post', 'Reject']) }),
    notify: () => ({ title: template(), text: template() }),
    set: () => ({
      values: [
        { name: 'a', value: template() },
        { name: 'b', value: r.pick(jsonTexts), json: r.chance(0.5) },
      ],
    }),
    command: () => ({
      script: r.chance(0.9) ? 'echo hi' : ' ',
      timeout: r.pick([0, 30]),
      params: { topic: template() },
      ...place(),
    }),
    screen: () => ({ screenTitle: template(), spec: template(), screenId: r.pick(['', 'board']) }),
    screenAction: () => ({
      environmentId: t.environmentId,
      screenId: 'board',
      action: 'move',
      params: { to: template() },
    }),
    screenData: () => ({
      environmentId: t.environmentId,
      screenId: 'board',
      op: r.pick(['load', 'save']),
      key: 'progress',
      value: template(),
      json: r.chance(0.3),
    }),
    workflow: () => ({
      kind: r.pick(['static', 'dynamic']),
      workflowId: r.pick([...t.definitions.keys(), '']),
      inputs: { topic: template() },
      goal: template(),
      title: template(),
      connectionId: account(),
      wait: r.chance(0.7),
    }),
    end: () => ({ output: template(), status: r.chance(0.85) ? 'completed' : 'failed' }),
  };
  const node = (key: string, type: NodeType): WorkflowNode =>
    nodeSchema.parse({
      id: key,
      key,
      type,
      title: r.chance(0.7) ? `${type} ${key}` : '',
      config: configs[type]?.() ?? {},
      onError: r.chance(0.2) ? 'continue' : 'stop',
      retries: r.chance(0.2) ? 1 + r.below(2) : 0,
      retryDelay: r.pick([0, 30]),
    });
  const nodes = [
    nodeSchema.parse({
      id: 'start',
      key: 'start',
      type: 'start',
      config: { inputs: [{ name: 'topic', default: 'shields' }] },
    }),
    ...keys.slice(1).map((key) => node(key, r.pick(kinds))),
  ];
  const ports: Partial<Record<NodeType, string[]>> = {
    condition: ['true', 'false'],
    loop: ['each', 'done'],
    confirm: ['approved', 'rejected'],
    end: [],
  };
  const edges: WorkflowDefinition['graph']['edges'] = [];
  const connect = (source: string, port: string, target: string) =>
    edges.push({ id: `e${edges.length}`, source, sourcePort: port, target });
  nodes.forEach((from, index) => {
    const later = nodes.slice(index + 1);
    for (const port of ports[from.type as NodeType] ?? ['out']) {
      if (later.length && r.chance(0.9)) connect(from.id, port, r.pick(later.slice(0, 3)).id);
      if (later.length && r.chance(0.25)) connect(from.id, port, r.pick(later).id);
      // Now and then back to an earlier step, as a review loop goes.
      if (index > 1 && r.chance(0.12)) connect(from.id, port, nodes[1 + r.below(index)].id);
    }
    if (later.length && r.chance(0.15)) connect(from.id, 'error', r.pick(later).id);
  });
  return {
    name: r.pick(['Review', 'Build the game', 'Ünïcode']),
    description: '',
    graph: { nodes, edges },
    runsOn: '',
    elsewhere: true,
    createdAt: 'now',
    updatedAt: 'now',
    createdBy: { kind: 'user' },
    updatedBy: { kind: 'user' },
  };
}

const failures: Partial<Message>[] = [
  { status: 'error', error: 'Overloaded' },
  { status: 'error', error: 'This response was interrupted when the app closed.' },
  { status: 'error', error: 'This response is no longer running.' },
  { status: 'error', error: 'The relay request expired.' },
  { status: 'error', error: 'It never reached the other computer. Try again.' },
  { status: 'error', error: 'API Error: 429 rate limit' },
  { status: 'error', usageLimit: { text: "You've hit your session limit", revision: 1 } },
  { status: 'cancelled' },
  { status: 'cancelled', error: 'Stopped by its computer.' },
];
/** Ends some of the replies that run, one way or another. */
function reply(r: Random, t: ReturnType<typeof testHost>) {
  for (const conversation of t.conversations.values()) {
    const last = conversation.messages.at(-1);
    if (last?.status !== 'running' || r.chance(0.4)) continue;
    if (r.chance(0.12)) {
      last.questions = [
        {
          id: `q${r.below(3)}`,
          revision: 1,
          status: r.pick(['pending', 'answered']),
          questions: [{ id: 'a', question: 'Which **branch**?', header: '', options: [] }],
        } as never,
      ];
      continue;
    }
    const { status = 'complete', ...extra } = r.chance(0.25) ? r.pick(failures) : {};
    t.answer(conversation.id, r.pick(texts), status, {
      ...extra,
      ...(r.chance(0.3) ? { screens: [{ id: 'board', title: 'Board' } as never] } : {}),
    });
  }
}
function reading(r: Random, now: number): UsageSnapshot {
  const at = Math.floor(now / 1000);
  const window = (id: string, minutes: number) => ({
    id,
    label: id,
    usedPercent: r.pick([null, 10, 60, 95, 100]),
    resetsAt: r.pick([null, at + 600, at + 86_000, at - 60, new Date(now + 9e7).toISOString()]),
    windowMinutes: minutes,
    model: null,
    bucket: r.pick(['claude', 'codex']),
  });
  return {
    provider: 'claude',
    checkedAt: at - r.pick([0, 60, 400]),
    // Some accounts have limits of another length than the usual ones.
    windows: [
      window('5-hour', r.pick([300, 300, 180])),
      window('Weekly', r.pick([10080, 10080, 43200])),
    ],
    context: null,
    detail: '',
    ...(r.chance(0.2)
      ? {
          live: {
            accountChanged: '',
            authMode: null,
            planType: null,
            limitStatus: {
              status: r.pick(['rejected', 'allowed']),
              limitType: r.pick(['five_hour', 'seven_day', 'other']),
              resetsAt: at + 1200,
              usingOverage: null,
              checkedAt: at,
            },
          },
        }
      : {}),
  };
}
/** What happens around a run between two looks at it. */
function world(r: Random, t: ReturnType<typeof testHost>) {
  t.advance(r.pick([2_000, 2_000, 10_000, 60_000, 900_000, 3_600_000]));
  reply(r, t);
  for (const [job, known] of t.commands) {
    if (known.outcome || r.chance(0.4)) continue;
    if (r.chance(0.2)) t.holdCommand(job, r.pick(['build', 'room', 'computer', undefined]));
    else
      t.endCommand(job, {
        stdout: r.pick(texts),
        ...(r.chance(0.3)
          ? r.pick([
              { exitCode: 3, stderr: ' broken ' },
              { exitCode: null },
              { timedOut: true },
              { stopped: true },
              { interrupted: true },
            ])
          : {}),
      });
  }
  if (r.chance(0.02)) t.commands.clear();
  const toggle = (set: Set<string>, value: string) =>
    set.has(value) ? set.delete(value) : set.add(value);
  if (r.chance(0.1)) toggle(t.offline, t.environmentId);
  if (r.chance(0.1)) toggle(t.signedOut, r.pick(t.connections));
  if (r.chance(0.1)) {
    const connection = r.pick(t.connections);
    if (!t.notReady.delete(connection)) t.notReady.set(connection, 'Waiting for its computer');
  }
  if (r.chance(0.2)) t.usage.set(r.pick(t.connections), reading(r, t.now()));
  for (const run of t.runs.values())
    if (run.status === 'running' && r.chance(0.4)) {
      run.status = r.pick(['completed', 'failed', 'stopped', 'paused']);
      run.output = r.pick([undefined, ...texts]);
      run.detail = r.pick(['', 'It broke']);
    }
}
/** What a person does to a run, written to the store by another device or on the driver's copy. */
async function person(r: Random, t: ReturnType<typeof testHost>, driver: RunDriver) {
  const act = (run: WorkflowRun) => {
    for (const question of run.questions) {
      if (question.status !== 'pending' || r.chance(0.4)) continue;
      const skipped = r.chance(0.2);
      question.status = r.chance(0.1) ? 'cancelled' : 'answered';
      question.revision++;
      if (skipped) question.skipped = true;
      question.answers = question.questions.map((asked) => ({
        id: asked.id,
        values: skipped
          ? []
          : asked.options.length
            ? [r.pick(asked.options).label]
            : [r.pick(words), 'and more'],
      }));
    }
    if (!r.chance(0.25)) return;
    const kind = r.pick(['pause', 'resume', 'resume', 'retry', 'skip', 'driver', 'stop'] as const);
    if (kind === 'stop' && r.chance(0.7)) return;
    const step = run.activations.length ? r.pick(run.activations).id : undefined;
    run.commands.push({
      id: crypto.randomUUID(),
      kind,
      at: new Date(t.now()).toISOString(),
      ...(kind === 'retry' || kind === 'skip' ? { activationId: step } : {}),
      ...(kind === 'driver' ? { driver: { preferred: t.environmentId, elsewhere: false } } : {}),
    });
  };
  if (r.chance(0.5)) return act(driver.run);
  const saved = (await t.store.read([driver.id])).docs[0];
  const run = saved && readRun(saved.body);
  if (!run) return;
  act(run);
  const body = run as unknown as Record<string, unknown>;
  const put = await t.store.put({ id: driver.id, kind: 'run', expected: saved.revision, body });
  if (put.ok && r.chance(0.5)) driver.absorb(readRun(body)!, put.doc.revision);
}

function driverChoice(r: Random, t: ReturnType<typeof testHost>) {
  return {
    preferred: t.environmentId,
    elsewhere: r.chance(0.8),
    ...(r.chance(0.2) ? { continueOn: [t.environmentId] } : {}),
  };
}
async function staticScenario(seed: number) {
  const r = random(seed);
  const t = testHost();
  const child = workflow(random(seed + 7_000_000), t);
  const childId = crypto.randomUUID();
  t.definitions.set(childId, { body: child, revision: 2 });
  const definition = workflow(r, t);
  const id = crypto.randomUUID();
  if (r.chance(0.5)) {
    // Its assistant's chat, whose account a step may follow.
    const chat = crypto.randomUUID();
    definition.assistant = { conversationId: chat };
    const location = { computerId: t.computerId, environmentId: t.environmentId, path: '' };
    await t.host.startChat({
      id: chat,
      title: 'Assistant',
      location,
      settings: {
        provider: 'claude',
        model: '',
        reasoning: '',
        instructions: '',
        connectionId: r.pick(t.connections),
      },
      text: 'Build it.',
    });
    t.answer(chat, 'Built.');
  }
  t.definitions.set(id, { body: definition, revision: 3 });
  const fired = r.chance(0.4)
    ? {
        nodeId: 'start',
        kind: 'watch',
        payload: JSON.parse(r.pick(jsonTexts.filter((text) => /^[{[].*[}\]]$/.test(text)))),
        text: r.pick(words),
        key: 'pr-7',
        previous: r.pick(['', 'abc']),
        headers: { 'x-event': 'push' },
      }
    : undefined;
  const run = staticRun(
    id,
    definition,
    3,
    r.chance(0.5) ? { topic: r.pick(texts), zeal: 'x' } : {},
    driverChoice(r, t),
    r.pick([
      { kind: 'user' } as const,
      { kind: 'trigger', nodeId: 'start', trigger: 'watch' } as const,
      { kind: 'agent', conversationId: crypto.randomUUID() } as const,
    ]),
    t.now(),
    fired,
  );
  const driver = await t.driver(run);
  for (let look = 0; look < 14; look++) {
    if (r.chance(0.05)) driver.suspended = !driver.suspended;
    await driver.tick();
    if (driver.run.status !== 'running' && driver.run.status !== 'paused' && r.chance(0.6)) break;
    world(r, t);
    await person(r, t, driver);
  }
  if (r.chance(0.3)) await driver.stop('Stopped');
}

// ---- Dynamic runs -------------------------------------------------------------------------------

function call(
  r: Random,
  t: ReturnType<typeof testHost>,
  driver: RunDriver,
): [MissionTool, unknown] {
  const chat = () =>
    r.chance(0.9) && t.conversations.size
      ? r.pick([...t.conversations.keys()])
      : crypto.randomUUID();
  const task = () => r.pick(['art', 'code', 'test']);
  const maybe = (fields: Record<string, () => unknown>) =>
    Object.fromEntries(
      Object.entries(fields).flatMap(([name, value]) => (r.chance(0.5) ? [[name, value()]] : [])),
    );
  return r.pick<() => [MissionTool, unknown]>([
    () => ['dynamic_state', r.chance(0.5) ? {} : { include: ['plan', 'agents', 'accounts'] }],
    () => [
      'dynamic_plan',
      {
        tasks: [
          {
            id: task(),
            ...maybe({
              title: () => r.pick(words),
              description: () => 'All of it',
              status: () => r.pick(['planned', 'running', 'blocked', 'done']),
              dependsOn: () => [task()],
              phase: () => 'One',
              result: () => 'Good',
            }),
          },
        ],
        ...(r.chance(0.2) ? { remove: [task()] } : {}),
      },
    ],
    () => [
      'dynamic_spawn',
      {
        title: r.pick(['Artist', ' Coder ', 'Tester']),
        task: r.pick(['Draw it.', 'Write the code.']),
        ...maybe({
          taskId: task,
          computer: () => r.pick(['desktop', t.environmentId, 'nowhere']),
          folder: () => r.pick(['C:\\game', ' D:\\art ', '']),
          agent: () =>
            r.pick([
              { model: 'opus' },
              { account: 'home' },
              { account: 'Nobody' },
              { provider: 'codex', persistent: true, reasoning: 'high' },
              { provider: 'gemini' },
            ]),
          includeContext: () => false,
          after: () => [chat()],
        }),
      },
    ],
    () => [
      'dynamic_message',
      { chat: chat(), text: 'Go on.', ...maybe({ mode: () => r.pick(['next', 'steer']) }) },
    ],
    () => ['dynamic_stop', { chat: chat() }],
    () => [
      'dynamic_read',
      { chat: chat(), ...maybe({ what: () => r.pick(['reply', 'chat']), count: () => 2 }) },
    ],
    () => ['dynamic_chats', maybe({ scope: () => r.pick(['all', 'workflow']), query: () => 'A' })],
    () => [
      'dynamic_ask',
      {
        questions: [
          { id: 'a', question: 'Which art?', ...maybe({ header: () => 'Art' }) },
          ...(r.chance(0.4)
            ? [{ id: r.pick(['a', 'b']), question: 'Ship?', options: [{ label: 'Yes' }] }]
            : []),
        ],
      },
    ],
    () => [
      'dynamic_note',
      r.chance(0.7)
        ? { id: r.pick(['style', 'plan']), ...maybe({ title: () => 'Style', text: () => 'Flat' }) }
        : { id: 'style', delete: true },
    ],
    () => [
      'dynamic_wait',
      r.pick([
        { seconds: 90, reason: 'Look again' },
        { until: '2026-10-17T09:00:00Z' },
        { until: 'later' },
        {},
      ]),
    ],
    () => [
      'dynamic_screen',
      r.pick([
        { op: 'run', screen: 'board', action: 'move', params: { to: 2 } },
        { op: 'load', screen: 'board' },
        { op: 'save', screen: 'board', key: 'k', value: { a: 1 } },
        { op: 'run', screen: 'board' },
      ]),
    ],
    () => [
      'dynamic_run_workflow',
      r.chance(0.5)
        ? { id: r.pick([...t.definitions.keys(), 'gone', ' ']), inputs: { topic: 'x' } }
        : {
            goal: ' Build the level ',
            ...maybe({
              title: () => 'Level',
              folder: () => ({ path: 'C:\\level' }),
              orchestrator: () => r.pick([{ model: 'opus' }, { account: 'Work' }]),
              wait: () => r.chance(0.5),
            }),
          },
    ],
    () => ['dynamic_plan', { tasks: 'all' }],
    () =>
      r.chance(0.15)
        ? [
            'dynamic_complete',
            {
              summary: '\nAll done.\nMore.',
              ...maybe({ status: () => r.pick(['completed', 'failed']) }),
            },
          ]
        : ['dynamic_state', { include: ['history', 'notes', 'timers', 'questions', 'computers'] }],
  ])();
}
async function dynamicScenario(seed: number) {
  const r = random(seed);
  const t = testHost();
  t.definitions.set(crypto.randomUUID(), { body: workflow(r, t), revision: 1 });
  const run = newMission({
    title: r.pick(['Make a game', ' ']),
    text: r.pick(['Make a small game.\nWith swords.', 'x'.repeat(70)]),
    ...(r.chance(0.6)
      ? {
          location: {
            computerId: t.computerId,
            environmentId: t.environmentId,
            path: r.pick(['C:\\game', '']),
          },
        }
      : {}),
    orchestrator: {
      provider: r.pick(['claude', 'codex']),
      connectionId: r.pick(['', ...t.connections]),
      model: r.pick(['', 'opus']),
      reasoning: '',
    },
    driver: driverChoice(r, t),
    actor: { kind: 'user' },
    now: t.now(),
  });
  if (r.chance(0.3)) run.mission!.workers = { model: 'sonnet', reasoning: 'high' };
  const driver = await t.driver(run);
  for (let look = 0; look < 16; look++) {
    if (r.chance(0.04)) driver.suspended = !driver.suspended;
    await driver.tick(tickMission);
    if (driver.run.status !== 'running' && driver.run.status !== 'paused') break;
    for (let calls = r.below(4); calls > 0 && driver.run.status === 'running'; calls--) {
      const [tool, input] = call(r, t, driver);
      await missionCall(driver, tool, input).catch(() => {});
    }
    world(r, t);
    await person(r, t, driver);
  }
}

// ---- Rules --------------------------------------------------------------------------------------

function rules(seed: number) {
  const r = random(seed);
  const text = () => r.pick(texts);
  for (const value of [text(), r.pick(jsonTexts)]) {
    replyJson(value);
    loopItems(r.chance(0.5) ? value : replyJson(value));
    valueText(replyJson(value));
    stableText(replyJson(value) ?? null);
  }
  conditionHolds(
    r.pick([
      'contains',
      'notContains',
      'equals',
      'notEquals',
      'matches',
      'greater',
      'less',
      'empty',
      'notEmpty',
      'true',
    ]),
    text(),
    r.pick([text(), '\\d+', '^[A-Z]', '(', '\\p{L}']),
    r.chance(0.5),
  );
  const zones = [
    'UTC',
    'America/Sao_Paulo',
    'Europe/Berlin',
    'America/New_York',
    'Asia/Kolkata',
    'Australia/Lord_Howe',
    'Mars/Base',
  ];
  // Two years of times, the days the clocks change among them.
  const now = Date.parse('2026-01-01T00:00:00Z') + Math.floor(r.next() * 730 * 86_400_000);
  const days = [0, 1, 2, 3, 4, 5, 6].filter(() => r.chance(0.5));
  const at = `${String(r.below(24)).padStart(2, '0')}:${r.pick(['00', '15', '30', '59'])}`;
  latestSlot(
    {
      id: 's',
      enabled: true,
      every: r.pick(['minutes', 'hours', 'days', 'weeks']),
      interval: 1 + r.below(5),
      at: clockTime.parse(at),
      days,
      timezone: r.pick(zones),
      ...(r.chance(0.3) ? { since: new Date(now - r.below(9) * 86_400_000).toISOString() } : {}),
    },
    now,
  );
  withinHours(
    {
      days,
      from: at,
      to: r.pick(['08:00', '20:00', at]),
      timezone: r.pick(zones),
    },
    now,
  );
  untilTime(
    r.pick([
      '9:05',
      '23:59',
      '24:00',
      '2026-12-20',
      '2026-12-20T09:00',
      'Dec 20, 2026 2:30 PM',
      '',
      'now',
    ]),
    now,
  );
  const { items } = watchItems(
    r.pick([
      '[{"id": 1, "at": "a"}, {"id": "b", "at": null}, {"id": 1}]',
      '{"id": "x", "n": {"v": [2, {"b": 1, "a": 2}]}}\n{"id": "y"}',
      '{"prs": [{"id": 5}], "total": 1}',
      '{"id": 7, "labels": ["a"]}',
      '[]',
      'nope',
      text(),
    ]),
    r.pick(['id', 'id', 'n.v', '']),
    r.pick(['', 'at', 'n.v.1']),
  );
  watchChanges(r.chance(0.3) ? undefined : { '1': 'a', x: 'old' }, items, r.chance(0.5));
  markdownText(
    r.pick([
      '# Title\nSome **bold** and `code`\n\n- one\n- [x] two\n\n```js\nno\n```\n> quoted &amp; done',
      'Ask [me](http://x.y/(z)) <b>now</b><!-- hidden\nstill --> after',
      '| a | b |\n|---|:-:|\n| 1 | 2 |\n\n1. first\n   more *text* __here__',
      'a_b_c _d_ ~~e~~ \\*f\\* &#x41;&#66;&nope; ![img](u) [^1]',
      `${'long words here '.repeat(40)}\n\nnext`,
      text(),
    ]),
  );
  const candidates = Array.from({ length: 1 + r.below(4) }, (_, i) => ({
    connectionId: `c${i}`,
    ...(r.chance(0.8) ? { snapshot: reading(r, now) } : {}),
    running: r.below(3),
    lastUsed: r.below(5) * 1000,
  }));
  balancedAccount(
    candidates,
    { provider: r.pick(['claude', 'codex']), model: r.pick(['', 'fable']) },
    now,
  );
}

/** Copies of a run that two writers changed, merged. */
function merges(seed: number, run: WorkflowRun) {
  const r = random(seed);
  const changed = () => {
    const copy = structuredClone(run);
    const lists = ['activations', 'questions', 'agents', 'tasks', 'notes'] as const;
    for (const list of lists)
      for (const item of copy[list]) if (r.chance(0.3)) item.revision += 1 + r.below(2);
    if (r.chance(0.3)) copy.activations.pop();
    if (r.chance(0.3))
      copy.inbox.push({ id: `i${r.below(4)}`, at: 'now', kind: 'user', text: 'x' });
    if (r.chance(0.3)) copy.inbox.shift();
    if (r.chance(0.3)) copy.handled.push(`h${r.below(4)}`);
    if (r.chance(0.3))
      copy.status = r.pick(['running', 'paused', 'completed', 'failed', 'stopped']);
    if (r.chance(0.2)) copy.endedAt = 'then';
    if (r.chance(0.3)) copy.detail = r.pick(words);
    if (r.chance(0.3))
      copy.timers.push({
        id: `t${r.below(3)}`,
        at: 'now',
        reason: '',
        status: r.pick(['pending', 'fired']),
        createdAt: 'now',
      });
    if (r.chance(0.3))
      copy.alerts.push({
        id: `a${r.below(9)}`,
        kind: 'notify',
        title: '',
        text: '',
        at: `${r.below(9)}`,
      });
    return copy;
  };
  mergeRun(run, changed(), changed());
}

test.skipIf(!seeds)('workflows and their rules, made at random', { timeout: 0 }, async () => {
  for (let seed = firstSeed; seed < firstSeed + seeds; seed++) {
    await staticScenario(seed);
    await dynamicScenario(seed + 1_000_000);
    rules(seed);
    const t = testHost();
    const definition = workflow(random(seed), t);
    graphIssues(definition.graph);
    arrangeSteps(
      definition.graph.nodes,
      definition.graph.edges.map(({ source, target, sourcePort }) => ({
        source,
        target,
        sourcePort,
      })),
    );
    const body = definition as unknown as Record<string, unknown>;
    summarize({ id: crypto.randomUUID(), kind: 'definition', revision: 1, updatedAt: 'now', body });
    readDefinition({ ...definition, name: ' Spaced ' });
    const run = staticRun(
      crypto.randomUUID(),
      definition,
      1,
      {},
      { preferred: t.environmentId, elsewhere: true },
      { kind: 'user' },
      t.now(),
    );
    const driver = await t.driver(run);
    await driver.tick().catch(() => {});
    merges(seed, driver.run);
    summarize({
      id: crypto.randomUUID(),
      kind: 'run',
      revision: 1,
      updatedAt: 'now',
      body: driver.run as unknown as Record<string, unknown>,
    });
  }
});
