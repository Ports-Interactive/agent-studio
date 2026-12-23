// Writes workflows.json, the workspace the scenes of a workflow's page stand over: a workflow with
// runs behind it, one with every kind of step and one with every trigger, a run that waits for its
// user, and a dynamic workflow at work. Their documents are summed up as the store does:
//   node native/pictures/workspaces/workflows.mjs
import { createHash } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { readDefinition, readRun, summarize } from '../../../src/lib/workflow-model.ts';

const id = (name) => {
  const hex = createHash('sha256').update(`picture:${name}`).digest('hex');
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-4${hex.slice(13, 16)}-8${hex.slice(17, 20)}-${hex.slice(20, 32)}`;
};
/** A moment of the day the scenes stand on, whose window shows 15:00 UTC. */
const at = (hours, minutes = 0, seconds = 0) =>
  new Date(Date.UTC(2026, 11, 22, hours, minutes, seconds)).toISOString();

const [computer, desktop] = [id('computer'), id('pc')];
const [laptopComputer, laptop] = [id('laptop computer'), id('laptop')];
const [personal, work, codex] = [id('personal'), id('work'), id('codex')];
const atlas = { computerId: computer, environmentId: desktop, path: 'C:\\Projects\\atlas' };
const user = { kind: 'user', environmentId: desktop };

// ---- Chats ---------------------------------------------------------------------------------------

const settings = {
  provider: 'claude',
  model: 'opus',
  reasoning: '',
  instructions: '',
  connectionId: work,
};
const message = (chat, number, role, text, when, more = {}) => ({
  id: id(`${chat} ${number}`),
  role,
  blocks: [{ type: 'markdown', text }],
  status: 'complete',
  createdAt: when,
  ...(role === 'assistant'
    ? {
        runId: id(`${chat} ${number} run`),
        settings,
        modelName: 'Opus 5.6',
        executionLabel: 'Work · Desktop / Windows',
        durationMs: 64_000,
      }
    : {}),
  ...more,
});
const chat = (name, title, asked, answered, when, more = {}) => ({
  id: id(name),
  title,
  titleStatus: 'generated',
  settings,
  location: atlas,
  createdAt: when,
  updatedAt: when,
  messages: [
    message(name, 1, 'user', asked, when),
    message(name, 2, 'assistant', answered, when, more),
  ],
});
const running = { status: 'running', durationMs: undefined };
const conversations = [
  chat(
    'assistant',
    'Ship a change',
    'Draft a change, let the checks run over each file, and ask me before anything is posted.',
    'The workflow drafts the change, fixes what is left in the same chat, runs the checks for each file it touched and asks you before it posts.',
    at(10),
  ),
  chat(
    'drafting',
    'Ship a change · Draft the change',
    'Draft The sidebar.',
    'The sidebar keeps its width now. Three files changed.',
    at(14, 1),
  ),
  chat('testing', 'Ship a change · Run the checks', 'Run the checks.', 'Two', at(14, 5), running),
  chat(
    'Orchestrator 2',
    'Make the sound effects',
    'Go on with the workflow.',
    'The footsteps are being made. The doors wait for the usage limit.',
    at(14, 8),
  ),
  chat('Footsteps', 'Footsteps', 'Make the footsteps.', 'Gravel is done.', at(14, 3), running),
  chat(
    'plain',
    'Rename the settings page',
    'Rename the settings page to Preferences.',
    'The page is called Preferences now.',
    at(9),
  ),
];

// ---- Workflows -----------------------------------------------------------------------------------

const node = (key, type, title, x, y, config = {}, more = {}) => ({
  id: key,
  key,
  type,
  title,
  position: { x, y },
  config,
  onError: 'stop',
  retries: 0,
  retryDelay: 0,
  notes: '',
  ...more,
});
const edge = (source, sourcePort, target) => ({
  id: `${source}-${sourcePort}-${target}`,
  source,
  sourcePort,
  target,
});
const definition = (name, nodes, edges, more = {}) => ({
  name,
  description: '',
  graph: { nodes, edges },
  runsOn: desktop,
  elsewhere: true,
  createdAt: at(10),
  updatedAt: at(12),
  createdBy: user,
  updatedBy: user,
  ...more,
});

const shipping = [
  node('start', 'start', 'Manual', 144, 0, {
    trigger: 'manual',
    inputs: [
      { name: 'topic', label: 'Topic', default: 'The sidebar', multiline: false },
      { name: 'details', label: 'Details', default: '', multiline: true },
    ],
  }),
  node(
    'draft',
    'agent',
    'Draft the change',
    144,
    160,
    {
      provider: 'claude',
      connectionId: work,
      model: 'opus',
      reasoning: 'max',
      environmentId: desktop,
      path: atlas.path,
      prompt: 'Draft {{input.topic}}.\n\n{{input.details}}\n\nName the files you touched.',
      json: true,
      schema: '{ "files": ["string"] }',
    },
    { retries: 2, retryDelay: 30, onError: 'continue' },
  ),
  node('check', 'condition', 'Anything left to fix?', 144, 330, {
    left: '{{draft.output}}',
    op: 'contains',
    right: 'TODO',
    ignoreCase: true,
  }),
  node('fix', 'message', 'Fix it', 0, 500, {
    target: 'step',
    step: 'draft',
    text: 'Fix what is left.',
    mode: 'next',
    wait: true,
  }),
  node('files', 'loop', 'Each file', 288, 500, { items: '{{draft.json.files}}', parallel: true }),
  node('test', 'command', 'Run the checks', 432, 690, {
    shell: 'bash',
    script: 'npm test -- "$PARAM_FILE"',
    environmentId: desktop,
    path: atlas.path,
    params: { file: '{{files.item}}' },
    timeout: 600,
  }),
  node('post', 'confirm', 'Post it?', 144, 860, {
    header: 'Review',
    question: 'Post the change to the team?',
    approve: 'Post',
    reject: 'Skip',
  }),
  node('end', 'end', 'End', 288, 1040, { output: '{{draft.output}}', status: 'completed' }),
];
const ways = [
  edge('start', 'out', 'draft'),
  edge('draft', 'out', 'check'),
  edge('check', 'true', 'fix'),
  edge('check', 'false', 'files'),
  edge('fix', 'out', 'check'),
  edge('files', 'each', 'test'),
  edge('files', 'done', 'end'),
  edge('test', 'error', 'post'),
  edge('post', 'approved', 'end'),
];
const flow = definition('Ship a change', shipping, ways, {
  description: 'Drafts a change, checks it and asks before it goes out.',
  assistant: { conversationId: id('assistant') },
});

const board = { environmentId: desktop, screenId: 'costs' };
/** A step of each kind, each connected to the one below it. */
const kinds = [
  ['agent', 'agent', 'Summarize', { provider: 'codex', connectionId: codex, prompt: 'Sum it up.' }],
  [
    'message',
    'message',
    'Tell the chat',
    { target: 'chat', conversationId: id('plain'), text: 'It is done.' },
  ],
  ['read', 'read', 'Read the reply', { target: 'step', step: 'agent', what: 'messages', count: 3 }],
  ['condition', 'condition', 'Is it long?', { left: '{{read.output}}', op: 'isEmpty' }],
  ['loop', 'loop', 'Each line', { items: 'one\ntwo' }],
  ['merge', 'merge', 'Wait for both', {}],
  ['wait', 'wait', 'Until morning', { mode: 'until', until: '08:30' }],
  ['pause', 'wait', 'A while', { mode: 'for', amount: 20, unit: 'minutes' }],
  [
    'ask',
    'ask',
    'Which one?',
    { header: 'Style', question: 'Which style?', choices: ['Realistic', 'Soft'], multiple: true },
  ],
  ['confirm', 'confirm', 'Go on?', { question: 'Go on?' }],
  ['notify', 'notify', 'Say so', { title: 'Done', text: '{{agent.output}}' }],
  [
    'set',
    'set',
    'Names',
    {
      values: [
        { name: 'branch', value: 'release', json: false },
        { name: 'files', value: '["a", "b"]', json: true },
      ],
    },
  ],
  ['command', 'command', 'Build', { shell: 'powershell', script: 'cargo build', path: atlas.path }],
  ['screen', 'screen', 'A dashboard', { screenTitle: 'Costs', spec: 'Costs by day.' }],
  ['action', 'screenAction', 'Refresh it', { ...board, action: 'refresh' }],
  [
    'data',
    'screenData',
    'Its totals',
    { ...board, op: 'save', key: 'totals', value: '{{set.json.files}}' },
  ],
  [
    'child',
    'workflow',
    'Ship it',
    { kind: 'static', workflowId: id('flow'), inputs: { topic: 'The toolbar' } },
  ],
  ['goal', 'workflow', 'Find the cause', { kind: 'dynamic', goal: 'Find why it is slow.' }],
  ['end', 'end', 'End', { output: 'All of it.', status: 'failed' }],
].map(([key, type, title, config], number) =>
  node(key, type, title, (number % 6) * 270, 150 + Math.floor(number / 6) * 150, config),
);
const leaves = { condition: 'true', loop: 'each', confirm: 'approved' };
const down = kinds.flatMap(({ key, type }, number) => {
  const below = kinds[number + 6];
  return below ? [edge(key, leaves[type] ?? 'out', below.key)] : [];
});
const every = definition(
  'Every step',
  [node('start', 'start', 'Manual', 0, 0, { trigger: 'manual' }), ...kinds],
  [edge('start', 'out', 'agent'), ...down],
);

const weekdays = { days: [1, 2, 3, 4, 5], from: '08:00', to: '20:00', timezone: 'Europe/Lisbon' };
const triggers = [
  [
    'schedule',
    'Every morning',
    {
      schedules: [
        {
          ...{ id: 'morning', enabled: true, every: 'days', interval: 1, at: '09:00' },
          ...{ days: [], timezone: 'Europe/Lisbon' },
        },
        {
          ...{ id: 'weekly', enabled: true, every: 'weeks', interval: 2, at: '18:30' },
          ...{ days: [1, 4], timezone: 'Europe/Lisbon' },
        },
      ],
      overlap: 'skip',
    },
  ],
  ['chat', 'After a reply', { chat: { events: ['completed', 'failed'], path: atlas.path } }],
  ['workflow', 'After a run', { workflow: { workflowId: id('flow'), statuses: ['completed'] } }],
  ['webhook', 'A push', { webhook: { secret: 'example0'.repeat(8), signing: '' } }],
  ['computer', 'The laptop is back', { computer: { environmentId: laptop, event: 'online' } }],
  ['usage', 'The limit reset', { usage: { provider: 'claude' } }],
  [
    'watch',
    'New reviews',
    {
      watch: {
        ...{ shell: 'bash', script: 'gh pr list --json number,updatedAt', path: atlas.path },
        ...{ every: 10, unit: 'minutes', id: 'number', version: 'updatedAt' },
      },
      hours: weekdays,
      overlap: 'queue',
    },
  ],
].map(([kind, title, config], number) =>
  node(kind, 'start', title, (number % 4) * 300, Math.floor(number / 4) * 170, {
    trigger: kind,
    ...config,
  }),
);
const triggered = definition('Every trigger', triggers, [], { automatic: false });

// ---- Runs ----------------------------------------------------------------------------------------

const step = (name, nodeId, status, start, end, more = {}) => ({
  id: id(`run ${name}`),
  revision: 1,
  nodeId,
  scope: '',
  status,
  attempts: 1,
  createdAt: at(14),
  startedAt: at(14, ...start),
  ...(end ? { endedAt: at(14, ...end) } : {}),
  ...more,
});
const base = {
  detail: '',
  createdAt: at(14),
  updatedAt: at(14, 9),
  startedAt: at(14),
  createdBy: user,
  driver: { preferred: desktop, elsewhere: true },
};
const event = (seq, when, kind, text, more = {}) => ({ seq, at: when, kind, text, ...more });
const stepAgent = (name, activation, status, more = {}) => ({
  conversationId: id(name),
  revision: 1,
  role: 'step',
  title: name,
  activationId: id(`run ${activation}`),
  environmentId: desktop,
  connectionId: work,
  provider: 'claude',
  model: 'opus',
  reasoning: 'max',
  status,
  after: [],
  startedAt: at(14, 1),
  ...more,
});
const output = [
  '| File | Checks |',
  '| --- | --- |',
  '| sidebar.rs | 12 passed |',
  '| row.rs | 4 passed |',
  '',
  'The width was read before the window had one.',
].join('\n');
const run = {
  ...base,
  mode: 'static',
  title: 'Ship a change',
  status: 'running',
  detail: 'Each file running',
  definition: { id: id('flow'), revision: 3, name: 'Ship a change' },
  inputs: { topic: 'The sidebar', details: 'Its width jumps when a chat opens.' },
  graph: { nodes: shipping, edges: ways },
  agents: [
    stepAgent('drafting', 'draft', 'done', { endedAt: at(14, 5) }),
    stepAgent('testing', 'two', 'running'),
  ],
  activations: [
    step('start', 'start', 'done', [0], [0, 1]),
    step('draft', 'draft', 'done', [0, 1], [3], {
      attempts: 2,
      conversationId: id('drafting'),
      output: { text: output, json: { files: ['sidebar.rs', 'row.rs'] } },
    }),
    step('check', 'check', 'done', [3], [3, 1], { output: { port: 'true' } }),
    step('fix', 'fix', 'done', [3, 1], [5], {
      conversationId: id('drafting'),
      output: { text: 'Nothing is left.' },
    }),
    step('again', 'check', 'done', [5], [5, 1], { output: { port: 'false' } }),
    step('files', 'files', 'running', [5, 1], undefined, {
      loop: {
        items: ['sidebar.rs', 'row.rs', 'mod.rs'],
        next: 3,
        done: 1,
        outputs: ['x'],
        parallel: true,
        finished: [0],
      },
    }),
    step('one', 'test', 'done', [5, 2], [6], {
      scope: `${id('run files')}#0`,
      output: { text: '12 passed' },
    }),
    step('two', 'test', 'running', [5, 3], undefined, {
      scope: `${id('run files')}#1`,
      conversationId: id('testing'),
    }),
    step('three', 'test', 'failed', [5, 4], [7], {
      scope: `${id('run files')}#2`,
      error: 'One test failed: the sidebar keeps its width.',
    }),
    step('post', 'post', 'waiting', [7], undefined, {
      waitFor: 'question',
      wait: 'Waiting for approval',
      questionId: id('post it'),
    }),
  ],
  questions: [
    {
      id: id('post it'),
      revision: 0,
      status: 'pending',
      source: 'step',
      activationId: id('run post'),
      confirm: { approve: 'Post', reject: 'Skip' },
      createdAt: at(14, 7),
      questions: [
        {
          id: 'answer',
          header: 'Review',
          question: 'Post the change to the team?',
          options: [
            { label: 'Post', description: '' },
            { label: 'Skip', description: '' },
          ],
          multiSelect: false,
        },
      ],
    },
  ],
};
const runEvents = [
  event(1, at(14), 'driver', 'Runs on Desktop'),
  event(2, at(14, 2), 'account', 'Draft the change goes on with Work'),
];
/** The day before, whose runs are over. */
const before = (whole) =>
  JSON.parse(JSON.stringify(whole).replaceAll('2026-12-22T', '2026-12-21T'));
const failed = before({
  ...run,
  status: 'failed',
  detail: '',
  endedAt: at(14, 7),
  questions: [],
  agents: run.agents.slice(0, 1),
  createdBy: { kind: 'schedule', scheduleId: 'morning' },
  trigger: { nodeId: 'start', kind: 'schedule', text: 'Every day at 09:00' },
  activations: run.activations.slice(0, 5).concat([
    step('failed files', 'files', 'failed', [5, 1], [7], {
      error: 'npm: command not found\n  at Run the checks (item 2)',
    }),
  ]),
});
const failedEvents = before([
  ...runEvents,
  event(3, at(14, 4), 'driver', 'Goes on on Laptop'),
  event(4, at(14, 7), 'failed', 'The run failed'),
]);
const ended = before({
  ...run,
  createdAt: at(11),
  startedAt: at(11),
  status: 'completed',
  detail: '',
  endedAt: at(14, 9),
  questions: [],
  agents: run.agents.slice(0, 1),
  output,
  activations: run.activations
    .slice(0, 5)
    .concat([
      step('ended files', 'files', 'skipped', [5, 1], [5, 1]),
      step('ended', 'end', 'done', [9], [9]),
    ]),
});
const endedEvents = before([...runEvents, event(3, at(14, 9), 'completed', 'The run completed')]);

const agent = (name, role, status, more = {}) => ({
  conversationId: id(name),
  revision: 1,
  role,
  title: name,
  environmentId: desktop,
  connectionId: work,
  provider: 'claude',
  model: 'opus',
  reasoning: 'max',
  status,
  after: [],
  startedAt: at(14, 1),
  ...more,
});
const task = (name, title, status, dependsOn, more = {}) => ({
  id: name,
  revision: 1,
  title,
  description: '',
  status,
  dependsOn,
  phase: '',
  result: '',
  createdAt: at(14, 1),
  updatedAt: at(14, 1),
  ...more,
});
const note = (name, title, text, author) => ({
  id: name,
  revision: 1,
  title,
  text,
  author,
  updatedAt: at(14, 6),
});
const mission = {
  ...base,
  mode: 'dynamic',
  title: 'Make the sound effects',
  status: 'running',
  mission: {
    text: 'Make every sound effect the game still lacks, and mix them to one level.',
    location: atlas,
    orchestrator: { provider: 'claude', connectionId: work, model: 'opus', reasoning: 'max' },
  },
  sessions: [
    {
      ...{ conversationId: id('Orchestrator 1'), environmentId: laptop, connectionId: work },
      ...{ startedAt: at(14), endedAt: at(14, 2), reason: 'start', turns: 3, failures: 0 },
    },
    {
      ...{ conversationId: id('Orchestrator 2'), environmentId: desktop, connectionId: work },
      ...{ startedAt: at(14, 2), reason: 'driver', turns: 2, failures: 0 },
    },
  ],
  agents: [
    agent('Orchestrator 1', 'orchestrator', 'done', { environmentId: laptop, endedAt: at(14, 2) }),
    agent('Orchestrator 2', 'orchestrator', 'running'),
    agent('Footsteps', 'worker', 'running', { taskId: 'steps' }),
    agent('Footsteps on snow', 'worker', 'done', {
      taskId: 'steps',
      environmentId: laptop,
      endedAt: at(14, 6),
    }),
    agent('Doors', 'worker', 'waiting', { taskId: 'doors', wait: 'Usage limit until 15:20' }),
    agent('Scout', 'worker', 'done', { endedAt: at(14, 4) }),
  ],
  tasks: [
    task('list', 'List what is missing', 'done', [], { result: 'Eleven sounds, in three groups.' }),
    task('steps', 'Footsteps', 'running', ['list']),
    task('doors', 'Doors and chests', 'blocked', ['list'], { phase: 'Second' }),
    task('mix', 'Mix them all', 'planned', ['steps', 'doors'], {
      description: 'Levels that match.',
    }),
  ],
  notes: [
    note('style', 'Style', 'Dry, close and short. No reverb.', 'orchestrator'),
    note('rate', 'Format', '48 kHz, mono.', 'user'),
  ],
  questions: [
    {
      id: id('which'),
      revision: 0,
      status: 'pending',
      source: 'orchestrator',
      createdAt: at(14, 8),
      questions: [
        {
          id: 'a',
          header: 'Style',
          question: 'Realistic footsteps, or the soft ones?',
          options: [
            { label: 'Realistic', description: 'Gravel, wood and snow as recorded.' },
            { label: 'Soft', description: '' },
          ],
          multiSelect: false,
        },
      ],
    },
  ],
  children: [
    { runId: id('child'), revision: 1, title: 'Export the pack', wait: true, status: 'completed' },
  ],
};
const missionEvents = [
  event(1, at(14), 'driver', 'Runs on Laptop'),
  event(2, at(14), 'session', 'Orchestrator started'),
  event(3, at(14, 1), 'plan', '4 tasks planned'),
  event(4, at(14, 1), 'agent', 'Scout started', { conversationId: id('Scout') }),
  event(5, at(14, 2), 'driver', 'Goes on on Desktop'),
  event(6, at(14, 3), 'agent', 'Footsteps started', { conversationId: id('Footsteps') }),
  event(7, at(14, 4), 'agent', 'Scout finished', { conversationId: id('Scout') }),
  event(8, at(14, 6), 'note', 'Style noted'),
  event(9, at(14, 8), 'question', 'Realistic footsteps, or the soft ones?'),
];

// ---- What the store answers ----------------------------------------------------------------------

/** A document as both of the store's answers have it: its summary, with its body. */
const doc = (name, kind, revision, body, updatedAt) => {
  const read = kind === 'run' ? readRun(body) : readDefinition(body);
  if (!read) throw new Error(`the store does not read ${name}`);
  const whole = { id: id(name), kind, revision, updatedAt, body };
  return { ...whole, ...summarize(whole) };
};
const store = {
  store: 'local',
  ok: true,
  revision: 40,
  now: Date.parse(at(15)),
  docs: [
    doc('flow', 'definition', 3, flow, at(12)),
    doc('every', 'definition', 2, { ...every, createdAt: at(9) }, at(11)),
    doc('triggered', 'definition', 2, { ...triggered, createdAt: at(8) }, at(10)),
    doc(
      'checking',
      'definition',
      5,
      { ...flow, name: 'Check a change', assistant: undefined },
      at(9),
    ),
    doc('ended', 'run', 9, ended, at(14, 9)),
    doc('failed', 'run', 8, failed, at(14, 7)),
    doc(
      'running',
      'run',
      12,
      {
        ...run,
        title: 'Check a change',
        definition: { id: id('checking'), revision: 5, name: 'Check a change' },
      },
      at(14, 9),
    ),
    doc('mission', 'run', 7, mission, at(14, 8)),
  ],
  events: {
    [id('ended')]: endedEvents,
    [id('failed')]: failedEvents,
    [id('running')]: runEvents,
    [id('mission')]: missionEvents,
  },
  removed: [],
  leases: {
    [id('running')]: { holder: desktop, expiresAt: Date.parse(at(15, 1)) },
    [id('mission')]: { holder: desktop, expiresAt: Date.parse(at(15, 1)) },
  },
};
const state = {
  mode: 'local',
  standIn: false,
  revision: 40,
  error: '',
  memoryError: '',
  watches: {
    [`${id('triggered')}:watch`]: { looking: false, checkedAt: at(14, 50), items: 12 },
  },
  driving: [id('running'), id('mission')],
  running: 2,
  missions: { [id('Orchestrator 2')]: id('mission') },
  own: [],
  looked: true,
  unheard: {},
};

const cli = (provider, version, account) => ({
  id: provider,
  installed: true,
  version,
  auth: 'connected',
  detail: account,
  location: `C:\\Users\\you\\AppData\\Local\\Programs\\${provider}\\${provider}.exe`,
  account,
});
const clis = [
  cli('claude', '2.1.339', 'you@example.com'),
  cli('codex', '0.151.0', 'you@example.com'),
];
const workspace = {
  version: 3,
  installation: { id: desktop, computerId: computer, name: 'Desktop', platform: 'windows' },
  fleet: {
    computers: [
      { id: computer, name: 'Desktop' },
      { id: laptopComputer, name: 'Laptop' },
    ],
    environments: [
      { id: desktop, computerId: computer, name: 'Windows', platform: 'windows' },
      { id: laptop, computerId: laptopComputer, name: 'Windows', platform: 'windows' },
    ],
    accounts: [
      { id: id('personal account'), name: 'Personal', provider: 'claude', purpose: 'personal' },
      { id: id('work account'), name: 'Work', provider: 'claude', purpose: 'work' },
      { id: id('codex account'), name: 'Codex', provider: 'codex', purpose: 'personal' },
    ],
    connections: [
      {
        ...{ id: personal, environmentId: desktop, accountId: id('personal account') },
        profile: 'existing',
      },
      {
        ...{ id: work, environmentId: desktop, accountId: id('work account') },
        profile: 'isolated',
      },
      {
        ...{ id: codex, environmentId: desktop, accountId: id('codex account') },
        profile: 'existing',
      },
    ],
  },
  preferences: {
    lastProvider: 'claude',
    modelByProvider: { claude: 'opus', codex: 'gpt-6.3-astra' },
    reasoningByProvider: {},
    connectionByProvider: { claude: work, codex },
    recentLocations: [atlas, { ...atlas, path: 'C:\\Projects\\garden-planner' }],
  },
  accountColors: [
    { accountId: id('personal account'), color: 'orange' },
    { accountId: id('work account'), color: 'violet' },
    { accountId: id('codex account'), color: 'teal' },
  ],
  folderIcons: [],
  pins: [],
  appSessions: [
    { id: id('session'), environmentId: desktop, startedAt: '2026-12-21T08:30:00.000Z' },
  ],
  conversations,
  accounts: {
    clis,
    statuses: { [personal]: clis[0], [work]: clis[0], [codex]: clis[1] },
  },
  answers: { app_runs_workflows: true, workflows_state: state, workflow_store: store },
};

writeFileSync(
  new URL('workflows.json', import.meta.url),
  `${JSON.stringify(workspace, null, 1)}\n`,
);
