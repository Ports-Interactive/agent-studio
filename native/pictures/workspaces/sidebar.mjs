// Writes what the sidebar is pictured over: the workspaces beside this file and scenes/sidebar.json.
//
//   node native/pictures/workspaces/sidebar.mjs
import { writeFileSync } from 'node:fs';
import { writeScenes } from '../scenes/written.mjs';

const write = (file, value) =>
  writeFileSync(new URL(file, import.meta.url), `${JSON.stringify(value, null, 1)}\n`);
/** The nth id: chats from 1, places from 101, and what belongs to them after. */
const id = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const at = (time) => new Date(time.includes('T') ? time : `2026-12-22T${time}:00Z`).toISOString();
const ms = (time) => Date.parse(at(time));

const PC = id(101),
  WIN = id(102),
  WSL = id(103),
  VPS = id(104),
  LINUX = id(105);
const PERSONAL = id(111),
  CODEX = id(112),
  WORK = id(113),
  GEMINI = id(114);
const [cPersonal, cCodex, cWork, cGemini, cWsl, cLinux] = [121, 122, 123, 124, 125, 126].map(id);
const place = (environmentId, path = '', computerId = PC) => ({ computerId, environmentId, path });
const atlas = place(WIN, 'C:\\Projects\\atlas');
const garden = place(WIN, 'C:\\Projects\\garden-planner');
const relay = place(WSL, '/home/me/relay-tools');
const site = place(LINUX, '/srv/site', VPS);
const settings = (connectionId, model, provider) => ({
  provider:
    provider ??
    (connectionId === cCodex ? 'codex' : connectionId === cGemini ? 'gemini' : 'claude'),
  model,
  reasoning: 'high',
  instructions: '',
  connectionId,
});
const OPUS = [settings(cPersonal, 'opus'), 'Opus 5.6'];
const FABLE = [settings(cWork, 'fable'), 'Fable 5.1'];
const SONNET = [settings(cWork, 'sonnet'), 'Sonnet 5'];
const ASTRA = [settings(cCodex, 'gpt-6.3-astra'), 'GPT-6.3 Astra'];
const SOL = [settings(cCodex, 'gpt-5.6-sol'), 'GPT-5.6-Sol'];
const FLASH = [settings(cGemini, 'gemini-3.8-flash'), 'Gemini 3.8 Flash'];
const NEON = [settings(cGemini, 'gemini-4-neon'), 'Gemini 4 Neon'];
const HAIKU = [settings(cWsl, 'haiku'), 'Haiku 4.5'];
// A model of no known line, and one whose account is gone.
const OLDER = [settings(cPersonal, 'claude-3-5-sonnet-20241022'), 'claude-3-5-sonnet-20241022'];
const GONE = [settings(id(199), 'opus'), 'Opus 5.6'];
const REMOTE = [settings(cLinux, 'opus'), 'Opus 5.6'];

let made = 0;
/** A chat whose last reply is `reply`, sent a minute before it. */
function chat(n, title, [own, modelName], location, updated, reply = {}, more = {}) {
  const began = reply.createdAt ?? updated;
  const uuid = () => id(5000 + ++made);
  return {
    id: id(n),
    title,
    titleStatus: 'generated',
    settings: own,
    ...(location ? { location } : {}),
    createdAt: at(more.createdAt ?? updated),
    updatedAt: at(updated),
    messages: [
      {
        id: uuid(),
        role: 'user',
        blocks: [{ type: 'markdown', text: title }],
        status: 'complete',
        createdAt: at(began),
        ...(more.asked ?? {}),
      },
      {
        id: uuid(),
        role: 'assistant',
        blocks: [{ type: 'markdown', text: 'Done.' }],
        status: 'complete',
        runId: uuid(),
        settings: own,
        modelName,
        executionLabel: 'Personal · Desktop / Windows',
        durationMs: 64000,
        ...reply,
        createdAt: at(began),
      },
    ],
    ...(more.chat ?? {}),
  };
}
const running = (since, more = {}) => ({
  status: 'running',
  createdAt: since,
  blocks: [],
  durationMs: undefined,
  ...more,
});
const away = { chat: { archived: true } };
const step = (n, title, status) => ({ id: `s${n}`, title, status });

const conversations = [
  chat(1, 'Fix the flaky relay test', OPUS, atlas, '14:40'),
  chat(
    2,
    'Rework the importer so that a chat keeps its replies in order',
    ASTRA,
    place(WIN, 'C:\\Users\\me\\worktrees\\rework\\atlas'),
    '14:52',
    running('14:47', {
      plan: {
        revision: 1,
        steps: [
          step(1, 'Read the importer', 'complete'),
          step(2, 'Keep the order', 'running'),
          step(3, 'Test it', 'pending'),
        ],
      },
    }),
    {
      chat: {
        worktree: { id: id(970), folder: atlas.path, branch: 'agent-studio/rework', base: 'main' },
      },
    },
  ),
  chat(
    3,
    'Choose a cache for thumbnails',
    FABLE,
    atlas,
    '14:36',
    running('14:36', {
      questions: [
        {
          id: id(901),
          revision: 1,
          status: 'pending',
          questions: [
            {
              id: 'q',
              header: 'Cache',
              question: 'Which one?',
              options: [{ label: 'Disk', description: '' }],
              multiSelect: false,
            },
          ],
        },
      ],
    }),
  ),
  chat(
    4,
    'Migrate the settings store',
    SONNET,
    atlas,
    '14:30',
    running('13:58', {
      compactions: [{ id: 'c1', revision: 1, status: 'running', trigger: 'auto' }],
    }),
  ),
  chat(5, 'Draft the release notes', OPUS, atlas, '13:20', {
    status: 'error',
    createdAt: '13:00',
    durationMs: 60 * 60000,
    error: "You've hit your session limit · resets 4pm (UTC)",
    usageLimit: { revision: 1, text: "You've hit your session limit · resets 4pm (UTC)" },
    autoContinue: { at: at('16:01'), changedAt: at('14:00') },
  }),
  chat(6, 'Build the installer', ASTRA, atlas, '13:10', running('14:58', {})),
  chat(7, 'Run the browser suite', SOL, atlas, '13:05', running('14:20', {})),
  chat(8, 'Land the sync fix', OPUS, atlas, '13:00'),
  chat(9, 'Tidy the seed catalogue', NEON, garden, '12:40', running('14:59')),
  chat(10, 'Plan the spring beds', FLASH, garden, '12:00'),
  chat(
    11,
    'Review of the beds plan',
    ASTRA,
    garden,
    '12:05',
    running('14:51'),
    {
      asked: { senders: [{ chatId: id(10), name: 'Plan the spring beds' }] },
      chat: { startedBy: { chatId: id(10) } },
    },
  ),
  chat(
    12,
    'Watering rota',
    SONNET,
    garden,
    '11:50',
    {},
    {
      chat: { startedBy: { chatId: id(10) }, archived: true },
    },
  ),
  chat(13, 'What does a relay keep of a chat?', HAIKU, relay, '11:30'),
  chat(14, 'Convert a CSV of plants', OLDER, place(WIN), '11:00'),
  chat(15, 'Certificates for the site', REMOTE, site, '10:30'),
  chat(16, 'Pinned: the roadmap for the next quarter', FABLE, atlas, '09:00'),
  chat(17, 'Shopping list', GONE, place(WIN), '08:30'),
  // Compared side by side.
  chat(20, 'Compare parsers for the config', OPUS, atlas, '10:00'),
  chat(21, 'Compare parsers for the config', ASTRA, atlas, '10:00'),
  chat(22, 'Compare parsers for the config', FABLE, atlas, '10:00', running('14:10', {})),
  // Atop Active: snoozed until this start, and let go of by its limit.
  chat(30, 'Renew the signing certificate', OPUS, atlas, '2026-12-19T10:00:00Z', {}, away),
  chat(
    31,
    'Reply to the greenhouse supplier',
    SONNET,
    place(WIN),
    '2026-12-19T11:00:00Z',
    {},
    away,
  ),
  chat(
    32,
    'Translate the manual',
    FABLE,
    garden,
    '2026-12-21T12:00:00Z',
    {
      status: 'error',
      createdAt: '2026-12-21T12:00:00Z',
      error: "You've hit your session limit · resets 2pm (UTC)",
      usageLimit: { revision: 1, text: "You've hit your session limit · resets 2pm (UTC)" },
      autoContinue: { at: at('14:01'), changedAt: at('2026-12-21T12:30:00Z'), held: true },
    },
    away,
  ),
  // In History.
  chat(40, 'Speed up the first draw', ASTRA, atlas, '2026-12-22T08:10:00Z', {}, away),
  chat(41, 'Snoozed until tomorrow', OPUS, atlas, '2026-12-22T08:05:00Z', {}, away),
  chat(42, 'Fonts on the reader', SONNET, garden, '2026-12-21T16:00:00Z', {}, away),
  chat(43, 'Ports of the relay', HAIKU, relay, '2026-12-21T15:00:00Z', {}, away),
  chat(44, 'Trim the logs', OPUS, atlas, '2026-12-20T09:00:00Z', {}, away),
  chat(45, 'A question about soil', FLASH, place(WIN), '2026-12-16T09:00:00Z', {}, away),
  chat(46, 'Old experiment', OPUS, atlas, '2026-11-30T09:00:00Z', {}, away),
];
conversations.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
const lastOf = (n) => conversations.find((c) => c.id === id(n)).messages.at(-1).id;

const status = (id, account) => ({
  id,
  installed: true,
  version: '1.2.3',
  auth: 'ready',
  detail: 'Signed in',
  location: 'Windows',
  account,
});
const works = [
  {
    conversationId: id(6),
    weight: 'build',
    label: 'Build the installer `npm run tauri build`',
    since: ms('14:55'),
  },
  {
    conversationId: id(7),
    weight: 'run',
    run: 'tests',
    label: 'Run the browser tests `npx playwright test`',
    since: ms('14:30'),
  },
];
/** What the computer has left, for the meters at the foot. */
const usage = {
  at: ms('15:00'),
  cores: 32,
  cpu: { total: 38.4, studio: 21.6 },
  memory: { total: 64 * 2 ** 30, used: 41.2 * 2 ** 30, studio: 11.5 * 2 ** 30 },
  gpu: { total: 12.2, studio: 6.1 },
};
const turns = [
  {
    id: 't1',
    name: 'landing',
    landing: true,
    conversationId: id(8),
    purpose: 'Land the sync fix',
    askedAt: ms('14:00'),
    grantedAt: ms('14:10'),
  },
];
const workspace = {
  version: 3,
  installation: { id: WIN, computerId: PC, name: 'Desktop', platform: 'windows' },
  fleet: {
    computers: [
      { id: PC, name: 'Desktop' },
      { id: VPS, name: 'Studio server' },
    ],
    environments: [
      { id: WIN, computerId: PC, name: 'Windows', platform: 'windows' },
      {
        id: WSL,
        computerId: PC,
        name: 'WSL · Ubuntu',
        platform: 'wsl',
        distribution: 'Ubuntu',
        discoveredOn: WIN,
      },
      { id: LINUX, computerId: VPS, name: 'Linux', platform: 'linux' },
    ],
    accounts: [
      { id: PERSONAL, name: 'Personal', provider: 'claude', purpose: 'personal' },
      { id: CODEX, name: 'Codex', provider: 'codex', purpose: 'personal' },
      { id: WORK, name: 'Work', provider: 'claude', purpose: 'work' },
      { id: GEMINI, name: 'Google', provider: 'gemini', purpose: 'personal' },
    ],
    connections: [
      { id: cPersonal, environmentId: WIN, accountId: PERSONAL, profile: 'existing' },
      { id: cCodex, environmentId: WIN, accountId: CODEX, profile: 'existing' },
      { id: cWork, environmentId: WIN, accountId: WORK, profile: 'isolated' },
      { id: cGemini, environmentId: WIN, accountId: GEMINI, profile: 'existing' },
      { id: cWsl, environmentId: WSL, accountId: PERSONAL, profile: 'existing' },
      { id: cLinux, environmentId: LINUX, accountId: PERSONAL, profile: 'existing' },
    ],
  },
  preferences: {
    lastProvider: 'claude',
    modelByProvider: { claude: 'opus', codex: 'gpt-6.3-astra' },
    reasoningByProvider: {},
    connectionByProvider: { claude: cPersonal, codex: cCodex },
    recentLocations: [atlas, garden],
  },
  accountColors: [
    { accountId: PERSONAL, color: 'orange' },
    { accountId: CODEX, color: 'teal' },
    { accountId: WORK, color: 'violet' },
    { accountId: GEMINI, color: 'blue' },
  ],
  folderIcons: [
    { environmentId: WIN, path: atlas.path, icon: 'compass', chosenAt: at('2026-12-20T09:00:00Z') },
    { environmentId: WIN, path: garden.path, icon: 'flower', chosenAt: at('2026-12-20T09:00:00Z') },
    {
      environmentId: WSL,
      path: relay.path,
      icon: 'satellite',
      chosenAt: at('2026-12-20T09:00:00Z'),
    },
  ],
  pins: [
    { conversationId: id(16), at: at('09:10') },
    { conversationId: id(17), at: at('08:40') },
  ],
  snoozes: [
    { conversationId: id(30), lastMessageId: lastOf(30), at: at('2026-12-19T18:00:00Z') },
    { conversationId: id(31), lastMessageId: lastOf(31), at: at('2026-12-19T19:00:00Z') },
    { conversationId: id(41), lastMessageId: lastOf(41), at: at('15:00') },
  ],
  appSessions: [
    { id: id(951), environmentId: WIN, startedAt: at('2026-12-20T08:00:00Z') },
    { id: id(952), environmentId: WIN, startedAt: at('2026-12-21T14:30:00Z') },
    { id: id(953), environmentId: LINUX, startedAt: at('07:45') },
  ],
  comparisons: [
    {
      id: id(960),
      createdAt: at('10:00'),
      location: atlas,
      isolation: 'worktree',
      runs: [20, 21, 22].map((n, worktree) => ({
        conversationId: id(n),
        worktree,
        branch: `agent-studio/compare-00000000-${worktree + 1}`,
      })),
      at: at('10:00'),
    },
  ],
  conversations,
  accounts: {
    clis: [status('claude', 'me@example.com'), status('codex', 'me@example.com')],
    statuses: {
      [cPersonal]: status('claude', 'me@example.com'),
      [cCodex]: status('codex', 'me@example.com'),
      [cWork]: status('claude', 'work@example.com'),
      [cGemini]: status('gemini', 'me@example.com'),
      [cWsl]: status('claude', 'me@example.com'),
    },
  },
  answers: {
    pc_state: { revision: 1, reservations: [], works, turns },
    resource_usage: usage,
    set_shutdown_watch: { armed: true, running: [] },
    shutdown_watch: { armed: false, running: [] },
    manage_repository: { files: 3, commits: 1, kept: false },
  },
};
// The replies the app says run, which a scene can have report something.
const live = conversations.flatMap(({ id: conversationId, messages }) =>
  messages
    .filter(({ status, runId }) => status === 'running' && runId)
    .map(({ runId }) => ({ runId, conversationId, job: false, ended: false, seq: 0 })),
);
write('sidebar.json', { ...workspace, answers: { ...workspace.answers, live_runs: live } });

// A workspace without a chat, and one with workflows, their chats and chats not sent yet.
const { answers, ...plain } = workspace;
const nothing = { pins: [], snoozes: [], comparisons: [] };
write('sidebar-empty.json', {
  ...plain,
  ...nothing,
  conversations: [],
  answers: { ...answers, pc_state: { revision: 1, reservations: [], works: [], turns: [] } },
});
// Everything a chat can hold, run or wait for on the computer while one measures on it.
const doing = [
  chat(1, 'Measure the frame times', OPUS, atlas, '14:50', running('14:50')),
  chat(2, 'Profile the importer', ASTRA, atlas, '14:49', running('14:49')),
  chat(3, 'Build the installer', SONNET, atlas, '14:48', running('14:48')),
  chat(4, 'Run the browser suite', SOL, atlas, '14:47', running('14:47')),
  chat(5, 'Play the opening scene', NEON, garden, '14:46', running('14:46')),
  chat(6, 'Land the sync fix', FABLE, garden, '14:45', running('14:45')),
  chat(7, 'Wait for the landing', HAIKU, garden, '14:44', running('14:44')),
  chat(8, 'Hold the landing turn', OPUS, garden, '14:43', running('14:43')),
  chat(
    9,
    'Watch the nightly build',
    ASTRA,
    garden,
    '14:42',
    running('14:42', {
      compactions: [{ id: 'c1', revision: 1, status: 'running', trigger: 'auto' }],
    }),
  ),
  chat(10, 'Watch the deploy', OPUS, garden, '14:41'),
];
/** What the CLI of the last of them still runs, though its reply ended. */
const monitor = {
  id: 'watch',
  runId: doing.at(-1).messages.at(-1).runId,
  kind: 'monitor',
  label: 'Watch the deploy',
  elapsedMs: 60000,
};
const working = (n, label, more) => ({
  conversationId: id(n),
  weight: 'build',
  label,
  since: ms('14:55'),
  ...more,
});
const reservation = (n, chat, purpose, phase, more) => ({
  id: `pc-${n}`,
  conversationId: id(chat),
  purpose,
  scope: 'computer',
  phase,
  askedAt: ms('14:40'),
  waitingFor: [],
  held: 0,
  ...more,
});
const LANDING = 'the landing of example.com/me/atlas';
const turn = (n, chat, more) => ({
  id: `t${n}`,
  name: LANDING,
  landing: true,
  conversationId: id(chat),
  purpose: 'Land it',
  askedAt: ms('14:30'),
  ...more,
});
const measuring = {
  ...plain,
  ...nothing,
  conversations: doing,
  answers: {
    ...answers,
    background_work: [{ conversationId: id(10), runs: [monitor], monitored: true }],
    pc_state: {
      revision: 1,
      reservations: [
        reservation(1, 1, 'Frame times of the first draw', 'open', {
          openedAt: ms('14:58'),
          minutes: 5,
          held: 1,
        }),
      ],
      waiting: [id(2)],
      waits: [{ conversationId: id(2), since: ms('14:58'), label: 'Profile it' }],
      works: [
        working(3, 'Build the installer `npm run tauri build`'),
        working(4, 'Run the browser tests `npx playwright test`', { weight: 'run', run: 'tests' }),
        working(5, 'Play it `Game.exe`', { weight: 'run', run: 'game' }),
      ],
      turns: [turn(1, 8, { grantedAt: ms('14:31') }), turn(2, 7)],
      trains: [
        {
          id: 'train:atlas',
          repository: 'example.com/me/atlas',
          startedAt: ms('14:50'),
          cars: [
            {
              id: 'car-1',
              conversationId: id(6),
              purpose: 'Land the sync fix',
              branch: 'sync-fix',
              sha: '5e1f0c2',
              queuedAt: ms('14:46'),
              riding: true,
            },
          ],
        },
      ],
    },
  },
};
write('sidebar-measuring.json', measuring);
// The same in a window that opens as narrow as the sidebar gets.
write('sidebar-narrow.json', { ...measuring, device: { 'agent-studio.sidebar-width': '180' } });

const [REPORT, SITE, DIGEST, AUDIT, RUN] = [301, 302, 303, 304, 305].map(id);
const summary = {
  description: '',
  detail: '',
  questions: 0,
  running: 0,
  steps: 0,
  alerts: [],
  conversations: [],
  listed: [],
  schedules: [],
  triggers: [],
};
const run = (id, title, status, since, more = {}) => ({
  ...summary,
  id,
  kind: 'run',
  revision: 1,
  updatedAt: at(since),
  createdAt: at(since),
  title,
  status,
  mode: 'static',
  ...more,
});
const runs = [
  run(RUN, 'Nightly report', 'running', '14:20', {
    definitionId: REPORT,
    detail: 'Collect the numbers',
    running: 2,
    steps: 4,
    conversations: [id(61), id(62)],
  }),
  run(SITE, 'Ship the greenhouse site', 'running', '12:30', {
    mode: 'dynamic',
    detail: 'Building the order page',
    questions: 1,
    chat: id(63),
    conversations: [id(63), id(64)],
  }),
  run(AUDIT, 'Audit the dependencies', 'paused', '11:00', {
    mode: 'dynamic',
    chat: id(65),
    conversations: [id(65)],
  }),
];
const definitions = [
  {
    ...summary,
    id: REPORT,
    kind: 'definition',
    revision: 1,
    updatedAt: at('13:00'),
    title: 'Nightly report',
    mode: 'static',
    chat: id(66),
    conversations: [id(66)],
  },
  {
    ...summary,
    id: DIGEST,
    kind: 'definition',
    revision: 1,
    updatedAt: at('10:00'),
    title: 'Weekly digest of the garden',
    mode: 'static',
  },
];
const owned = (n, title, uses, updated, reply) => chat(n, title, uses, atlas, updated, reply);
const work = [
  chat(1, 'Fix the flaky relay test', OPUS, atlas, '14:40'),
  chat(10, 'Plan the spring beds', FLASH, garden, '12:00'),
  owned(61, 'Collect the numbers', ASTRA, '14:20', running('14:21')),
  owned(62, 'Check last night', OPUS, '14:22', running('14:22')),
  owned(63, 'Ship the greenhouse site', OPUS, '14:30', running('14:30')),
  owned(64, 'Build the order page', SONNET, '14:31', running('14:31')),
  owned(65, 'Audit the dependencies', OPUS, '11:05'),
  owned(66, 'Nightly report', OPUS, '09:00'),
];
work.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
const drafts = [
  {
    id: id(71),
    title: 'Water the tomatoes twice a week',
    location: garden,
    createdAt: ms('14:10'),
  },
  { id: id(72), title: 'Notes for the talk', location: place(WIN), createdAt: ms('14:05') },
];
write('sidebar-work.json', {
  ...plain,
  ...nothing,
  conversations: work,
  // What the app keeps of drafts, and what it says of its workflows.
  answers: {
    ...answers,
    load_drafts: {
      version: 1,
      drafts: drafts.map(({ id, title, location, createdAt }) => ({
        key: `scratch:${id}`,
        text: title,
        scratch: { computerId: location.computerId, location, createdAt },
        updatedAt: createdAt,
      })),
    },
    pc_state: { revision: 1, reservations: [], works: [], turns: [] },
    app_runs_workflows: true,
    workflows_state: {
      mode: 'local',
      standIn: false,
      revision: 1,
      error: '',
      memoryError: '',
      watches: {},
      driving: [],
      running: 0,
      missions: {},
      own: [],
      looked: true,
      unheard: {},
    },
    workflow_store: {
      revision: 1,
      now: ms('15:00'),
      docs: [...runs, ...definitions],
      removed: [],
      leases: {},
      store: 'local',
      events: {},
    },
  },
});

const still = { sidebarMotion: false };
const row = (n) => `[data-conversation="${id(n)}"]`;
const under = (n) => `[data-subchat="${id(n)}"]`;
const list = {
  sidebar: '.sidebar',
  modes: '.sidebar-modes',
  search: '.sidebar .search',
  scopes: '.conversation-tabs',
  tools: '.sidebar-tools',
};
/** The buttons at the foot, with the meters as Settings may have them. */
const foot = {
  'resources-meters': '.resource-tracker, .resource-compact',
  'resources-button': '.resource-button',
  'reservations-gauge': '.pc-button',
  costs: '.costs-button',
  connections: '.connections-button',
  settings: '.settings-button',
  'shut-down': '.shutdown-toggle',
};
const scene = (more) => ({ app: 'sidebar', place: id(1), look: still, whole: true, ...more });
const rowsOf = (...chats) => Object.fromEntries(chats.map((n) => [`chat:${id(n)}`, row(n)]));
const rows = rowsOf(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 13, 14, 15, 16, 17, 20);
// Those a window of a usual height has in sight.
const near = rowsOf(1, 2, 3, 4, 5, 6, 7, 8, 16, 17);
const headings = {
  'title:Snoozed': '#snoozed-heading',
  'title:Reset': '#reset-heading',
  'title:Pinned': '#pinned-heading-active',
  [`section:active/${PC}`]: '.computer-group-toggle[title="Desktop"]',
  [`section:active/${VPS}`]: '.computer-group-toggle[title="Studio server"]',
};
/** Has the chat that builds the installer tell that these sub-agents of it work, and no others. */
const subAgents = (revision, ...names) => {
  const agents = names.map((name) => ({ id: name, name, status: 'running', startMs: ms('14:59') }));
  const tool = { id: 'claude:agents', revision, category: 'agent', name: 'Agents', agents };
  const { runId } = conversations.find((chat) => chat.id === id(6)).messages.at(-1);
  return ['says', runId, [{ kind: 'tool', tool: { ...tool, status: 'running' } }]];
};
const three = subAgents(2, 'Read the bundler', 'Sign the package', 'Try it in a clean folder');
const one = subAgents(3, 'Sign the package');
const scenes = {
  // The meters as Settings may have them: slim among the buttons, in a row of their own, and as a
  // button.
  'sidebar-foot': scene({
    size: [260, 720],
    measures: { ...list, ...foot },
    shots: {
      rest: [['away']],
      gauge: [['hover', 'reservations-gauge']],
      meters: [['hover', 'resources-meters']],
      open: [['click', 'costs'], ['away']],
      on: [['click', 'shut-down'], ['away']],
    },
  }),
  'sidebar-foot-bars': scene({
    look: { ...still, resourceMeters: 'bars' },
    size: [260, 720],
    // The foot as a whole begins between two pixels, of which each side counts from another.
    measures: { ...list, tools: undefined, ...foot },
    shots: { rest: [['away']], meters: [['hover', 'resources-meters']] },
  }),
  'sidebar-foot-button': scene({
    look: { ...still, resourceMeters: 'button' },
    size: [260, 720],
    measures: { ...list, ...foot },
    shots: { rest: [['away']] },
  }),
  'sidebar-measuring': scene({
    app: 'sidebar-measuring',
    size: [260, 720],
    measures: { ...list, ...foot, ...rowsOf(1, 2, 3, 4, 5, 6, 7, 8, 9, 10) },
    shots: { rest: [['away']], gauge: [['hover', 'reservations-gauge']] },
  }),
  'sidebar-narrow': scene({
    app: 'sidebar-narrow',
    size: [260, 720],
    measures: { ...list, ...foot, ...rowsOf(1, 2, 3) },
    shots: { rest: [['away']] },
  }),
  'sidebar-narrow-bars': scene({
    app: 'sidebar-narrow',
    look: { ...still, resourceMeters: 'bars', sizes: { interface: 17 } },
    size: [260, 720],
    measures: { ...list, ...foot, ...rowsOf(1, 2, 3) },
    shots: { rest: [['away']] },
  }),
  'sidebar-empty': scene({
    app: 'sidebar-empty',
    place: undefined,
    size: [260, 720],
    measures: {
      ...list,
      'tab-history': '#conversation-tab-history',
      'mode-workflow': '#mode-workflow',
      new: '.sidebar-modes .icon-button',
      empty:
        '.conversation-section:not([hidden]) .sidebar-empty-state, .workflow-list .sidebar-empty-state',
    },
    shots: {
      active: [['away']],
      history: [['click', 'tab-history'], ['away']],
      workflow: [['click', 'mode-workflow'], ['away']],
      search: [['click', 'search'], ['type', 'x'], ['away']],
    },
  }),
  'sidebar-work': scene({
    app: 'sidebar-work',
    size: [260, 900],
    measures: {
      ...list,
      'mode-workflow': '#mode-workflow',
      [`run:${RUN}`]: '.running-workflows .conversation-row:nth-of-type(1) .conversation-item',
      [`draft:${id(71)}`]: '.scratch-item',
    },
    shots: { active: [['away']], workflow: [['click', 'mode-workflow'], ['away']] },
  }),
  // A larger interface text, whose rows, marks and buttons grow with it, and rounder corners.
  'sidebar-large': scene({
    look: { ...still, sizes: { interface: 17 }, corners: 1.5 },
    size: [300, 1560],
    measures: {
      ...list,
      ...rows,
      [`started:${id(11)}`]: under(11),
      ...headings,
      [`card:${id(31)}`]: '.snoozed-list .snoozed-chat',
      [`card:${id(32)}`]: '.reset-chats .snoozed-chat',
    },
    differs: [
      {
        why: "1.x moves this icon towards its text as the interface's text grows",
        at: [56, 1024, 24, 16],
      },
    ],
    shots: { rest: [['away']], nested: [['hover', `chat:${id(10)}`]] },
  }),
  // Groups folded away: a folder and two computers, and a session of History.
  'sidebar-folded': scene({
    size: [260, 1360],
    measures: {
      ...list,
      ...rowsOf(1, 2, 14, 16),
      [`section:active/${WSL}`]: '.computer-group-toggle[title="WSL · Ubuntu"]',
      [`section:active/${VPS}`]: '.computer-group-toggle[title="Studio server"]',
      [`folder:active/${PC}/${PC}/${WIN}/${WIN}/${garden.path}`]:
        '#conversation-panel-active .folder-group-toggle[title*="garden-planner"]',
    },
    shots: {
      active: [
        ['click', `section:active/${VPS}`],
        ['click', `section:active/${WSL}`],
        ['click', `folder:active/${PC}/${PC}/${WIN}/${WIN}/${garden.path}`],
        ['away'],
      ],
    },
  }),
  'sidebar-folded-history': scene({
    size: [260, 900],
    measures: {
      ...list,
      ...rowsOf(43, 44),
      'tab-history': '#conversation-tab-history',
      [`section:history/${id(952)}`]: '.conversation-session:nth-child(2) .session-group-toggle',
    },
    shots: {
      history: [['click', 'tab-history'], ['click', `section:history/${id(952)}`], ['away']],
    },
  }),
  // The page draws what lies under a menu's layer in greys, so only the menu is measured.
  'sidebar-menu': scene({
    size: [460, 1000],
    measures: {
      'chat-menu': '.conversation-context-menu',
      [`started:${id(11)}`]: under(11),
      ...rowsOf(5, 7, 16),
    },
    shots: {
      chat: [['menu', `chat:${id(5)}`], ['away']],
      running: [['menu', `chat:${id(7)}`], ['away']],
      pinned: [['menu', `chat:${id(16)}`], ['away']],
      started: [['menu', `started:${id(11)}`], ['away']],
    },
  }),
  'sidebar-menu-history': scene({
    size: [460, 1100],
    measures: {
      'chat-menu': '.conversation-context-menu',
      'tab-history': '#conversation-tab-history',
      ...rowsOf(41),
    },
    shots: { snoozed: [['click', 'tab-history'], ['menu', `chat:${id(41)}`], ['away']] },
  }),
  'sidebar-drag': scene({
    size: [260, 1360],
    // What moves half a pixel is drawn at a whole one, which the page does not tell of its places.
    measures: { ...list, ...rowsOf(1, 2, 3, 5, 7, 8, 10, 13, 16) },
    differs: [
      {
        why: 'what a drag moves lies on whole pixels of the display',
        at: [32, 608, 16, 192],
        tones: [3, 8].map((at) => `chat:${id(at)}`),
      },
    ],
    shots: {
      chat: [
        ['press', `chat:${id(8)}`],
        ['hover', `chat:${id(3)}`],
      ],
      down: [
        ['press', `chat:${id(1)}`],
        ['hover', `chat:${id(7)}`],
      ],
    },
  }),
  'sidebar-delete': scene({
    window: [900, 1000],
    size: [900, 1000],
    measures: {
      ...rowsOf(2, 10),
      'chat-menu': '.conversation-context-menu',
      'delete-chat': '.modal',
      'chat-menu/delete':
        '.conversation-context-menu .danger, .conversation-context-menu button:last-child',
    },
    shots: {
      running: [['menu', `chat:${id(2)}`], ['click', 'chat-menu/delete'], ['away']],
      along: [['menu', `chat:${id(10)}`], ['click', 'chat-menu/delete'], ['away']],
    },
  }),
  'sidebar-width': scene({
    window: [1200, 900],
    size: [560, 900],
    measures: { ...list, ...near, 'sidebar-resizer': '.sidebar-resizer' },
    shots: {
      narrow: [['click', 'sidebar-resizer'], ['away'], ['key', 'Home']],
      wide: [['click', 'sidebar-resizer'], ['away'], ['key', 'End']],
    },
  }),
  'sidebar-pointed': scene({
    size: [260, 1360],
    measures: {
      ...list,
      ...rows,
      [`started:${id(11)}`]: under(11),
      'mode-workflow': '#mode-workflow',
    },
    shots: {
      row: [['hover', `chat:${id(8)}`]],
      nested: [['hover', `chat:${id(10)}`]],
      started: [['hover', `started:${id(11)}`]],
      keyboard: [
        ['click', 'search'],
        ['key', 'Tab', 4],
      ],
    },
  }),
  // Sub-agents come and go under a chat at work and the rest of the list stays: the room of those that
  // ended, what comes while the pointer is on a row beneath, and what has to move on its way.
  'sidebar-keeps': scene({
    alone: true,
    look: {},
    size: [260, 900],
    measures: { ...list, ...near },
    shots: {
      three: [['away'], three],
      room: [['away'], three, one],
      pointed: [['hover', `chat:${id(8)}`], three],
      ...Object.fromEntries(
        [20, 60, 100].map((after) => [`comes-${after}ms`, [['away'], three, ['wait', after]]]),
      ),
      ...Object.fromEntries(
        [320, 360, 400].map((after) => [
          `closes-${after}ms`,
          [['away'], three, one, ['hover', `chat:${id(5)}`], ['away'], ['wait', after]],
        ]),
      ),
    },
  }),
  // Every state a row has, in a window high enough for all of Active.
  'sidebar-active': scene({
    size: [260, 1360],
    measures: { ...list, ...rows, [`started:${id(11)}`]: under(11) },
    shots: { rest: [['away']] },
  }),
  'sidebar-history': scene({
    size: [260, 720],
    measures: {
      ...list,
      'tab-history': '#conversation-tab-history',
      [`chat:${id(40)}`]: row(40),
      [`chat:${id(43)}`]: row(43),
    },
    shots: { rest: [['click', 'tab-history'], ['away']] },
  }),
  'sidebar-search': scene({
    size: [260, 720],
    measures: { ...list, [`chat:${id(9)}`]: row(9) },
    shots: {
      found: [['click', 'search'], ['type', 'garden'], ['away']],
      none: [['click', 'search'], ['type', 'zebra'], ['away']],
    },
  }),
};
writeScenes('sidebar', scenes);
