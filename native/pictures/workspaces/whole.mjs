// Writes what the whole window is pictured over, as its user meets it: whole.json beside this file.
// The chats are made up, about a page that shows the tides.
//
//   node native/pictures/workspaces/whole.mjs
import { readFileSync, writeFileSync } from 'node:fs';
import { writeScenes } from '../scenes/written.mjs';

const beside = (file) => new URL(file, import.meta.url);
const known = (file) => JSON.parse(readFileSync(beside(file), 'utf8'));
const write = (file, value) => writeFileSync(beside(file), `${JSON.stringify(value, null, 1)}\n`);
/** The nth id: chats from 1, places from 101, and what belongs to them after. */
const id = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const at = (time) => new Date(time.includes('T') ? time : `2026-12-22T${time}:00Z`).toISOString();
const ms = (time) => Date.parse(at(time));

const [PC, WIN, WSL, VPS, LINUX] = [101, 102, 103, 104, 105].map(id);
const [PERSONAL, CODEX, WORK, GEMINI] = [111, 112, 113, 114].map(id);
const [cPersonal, cCodex, cWork, cGemini, cWsl, cLinux] = [121, 122, 123, 124, 125, 126].map(id);
const place = (environmentId, path = '', computerId = PC) => ({ computerId, environmentId, path });
const tidepool = place(WIN, 'C:\\Projects\\tidepool');
const lantern = place(WIN, 'C:\\Projects\\lantern');
const buoys = place(WSL, '/home/me/buoys');
const site = place(LINUX, '/srv/harbour', VPS);
const providers = { [cCodex]: 'codex', [cGemini]: 'gemini' };
const settings = (connectionId, model, reasoning = 'high') => ({
  provider: providers[connectionId] ?? 'claude',
  model,
  reasoning,
  instructions: '',
  connectionId,
});
const OPUS = [settings(cPersonal, 'opus'), 'Opus 5.6'];
const FABLE = [settings(cWork, 'fable'), 'Fable 5.5'];
const SONNET = [settings(cWork, 'sonnet'), 'Sonnet 5.6'];
const ASTRA = [settings(cCodex, 'gpt-6.3-astra'), 'GPT-6.3 Astra'];
const SOL = [settings(cCodex, 'gpt-5.6-sol'), 'GPT-5.6 Sol'];
const NEON = [settings(cGemini, 'gemini-4-neon', ''), 'Gemini 4 Neon'];
const HAIKU = [settings(cWsl, 'haiku', ''), 'Haiku 5.5'];
const REMOTE = [settings(cLinux, 'opus'), 'Opus 5.6'];

let made = 0;
const uuid = () => id(5000 + ++made);
const words = (text) => ({ type: 'markdown', text });
const user = (text, time, more = {}) => ({
  id: uuid(),
  role: 'user',
  blocks: [words(text)],
  status: 'complete',
  createdAt: at(time),
  ...more,
});
const reply = ([own, modelName], blocks, time, more = {}) => ({
  id: uuid(),
  role: 'assistant',
  blocks,
  status: 'complete',
  runId: uuid(),
  settings: own,
  modelName,
  executionLabel: 'Personal · Desktop / Windows',
  durationMs: 64000,
  createdAt: at(time),
  ...more,
});
const chat = (n, title, [own], location, messages, more = {}) => ({
  id: id(n),
  title,
  titleStatus: 'generated',
  settings: own,
  ...(location ? { location } : {}),
  createdAt: messages[0].createdAt,
  updatedAt: messages.at(-1).createdAt,
  messages,
  ...more,
});
/** A chat of one question and its answer. */
const short = (n, title, uses, location, time, answer = {}, more = {}) =>
  chat(
    n,
    title,
    uses,
    location,
    [user(title, time), reply(uses, [words('Done.')], time, answer)],
    more,
  );

// The work of the long chat's replies.
const src = (file) => `${tidepool.path}\\src\\${file}`;
const note = (n, text) => ({ type: 'activity', text, progress: { id: `p${n}`, revision: 1 } });
const call = (tool) => ({
  type: 'activity',
  text: tool.name,
  tool: {
    ...{ revision: 1, category: 'tool', status: 'complete' },
    ...{ facts: [], sources: [], agents: [], ...tool },
  },
});
const read = (n, file) =>
  call({ id: `read${n}`, name: 'Read', operation: 'read', path: src(file), elapsedMs: 180 });
const edit = (name, file) =>
  call({ id: name, name: 'Edit', operation: 'edit', path: src(file), elapsedMs: 40 });
const run = (name, command, more = {}) =>
  call({
    ...{ id: name, name: 'Run command', operation: 'command', commandRun: true },
    ...{ command, shell: 'bash', elapsedMs: 4200, output: { lines: 12, bytes: 640, exitCode: 0 } },
    ...more,
  });
const thought = (n, text) => ({
  ...{ type: 'reasoning', id: `r${n}:0`, revision: 1, text, truncated: false },
});
const hunk = (from, lines) => ({
  oldStart: from,
  oldLines: lines.filter((line) => line[0] !== '+').length,
  newStart: from,
  newLines: lines.filter((line) => line[0] !== '-').length,
  lines,
});
const changed = (name, file, kind, ...hunks) => ({
  id: name,
  files: [{ path: src(file), kind, hunks }],
});
const drawing = [
  '+<script lang="ts">',
  "+  import { height, turns } from './tide';",
  '+  let { station, day } = $props();',
  '+  const points = $derived(turns(station, day));',
  '+</script>',
  '+',
  '+<svg viewBox="0 0 720 220" role="img" aria-label="Tide of the day">',
  '+  <path d={curve(points)} />',
  '+</svg>',
];
/** What the first reply answers: headings, a list, a table, code, a quote and numbered steps. */
const explained = `The page opens with a chart of the day’s tide now, and the table stays below it.

## What changed

- \`TideChart.svelte\` draws the curve from the same readings as the table, with **high and low water** marked.
- The next turn of the tide is told above it, as in your sketch.
- A station without readings says so instead of showing an empty chart.

| Station | High water | Low water | Range |
|---|---|---|---:|
| Porto Novo | 04:12, 16:38 | 10:21, 22:47 | 2.4 m |
| Ilha do Farol | 04:31, 16:55 | 10:44, 23:06 | 1.9 m |
| Barra Grande | 05:02, 17:24 | 11:13, 23:40 | 3.1 m |

Between two turns the water moves as half a cosine:

\`\`\`ts
export function height(from: Turn, to: Turn, at: number): number {
  // Between two turns the water moves as half a cosine.
  const share = (at - from.at) / (to.at - from.at);
  return from.height + ((to.height - from.height) * (1 - Math.cos(Math.PI * share))) / 2;
}
\`\`\`

> Heights are above chart datum, not above the sea bed.

1. Run \`npm run dev\` and open the page of a harbour.
2. Change the day with the arrows, or press <kbd>T</kbd> for today.`;
const pictured = `The same afternoon in Porto Novo, before and after:

<!-- files:pair -->

The three harbours with readings, and those without:

<!-- files:gallery -->

The chart takes the room the photo had, so the table begins **120 px higher** than it did.`;
const written = `The page tells what is new in three short parts, and prints on one sheet.

<!-- artifact:notes -->

The names of the harbours are as the readings spell them.`;
const [WHOLE, ASKS, PLANS] = [1, 2, 3];
const titles = [
  'Read the readings of the wind',
  'Draw the wind under the tide',
  'Keep both in step',
  'Test both charts',
];
const steps = (...done) =>
  titles.map((title, n) => ({ id: `s${n + 1}`, title, status: done[n] ?? 'pending' }));

const image = (name, bytes, width, height, more = {}) => ({
  ...{ name, mediaType: 'image/png', bytes, width, height, ...more },
});
const group = (name, run, files, more = {}) => ({
  ...{ id: name, revision: 1, runId: run, toolId: name, ...more },
  files: files.map((file, index) => ({ index, ...file })),
});
const [answered, steered, steerRun, shownRun] = [uuid(), uuid(), uuid(), uuid()];
const long = chat(WHOLE, 'Show the tide as a chart', OPUS, tidepool, [
  user(
    'The tide table is hard to read. Could the page open with a chart, as in this sketch?\n\nKeep the table below it, please.',
    '2026-12-21T16:10:00Z',
    {
      images: [
        {
          ...{ id: uuid(), name: 'sketch.png', mediaType: 'image/png', bytes: 300000 },
          hash: 'a'.repeat(64),
        },
      ],
    },
  ),
  reply(
    OPUS,
    [
      note(1, 'I’ll read how the table gets its readings, then draw the same ones.'),
      read(1, 'routes\\+page.svelte'),
      read(2, 'lib\\tide.ts'),
      call({
        ...{ id: 'grep1', name: 'Search file contents', operation: 'grep', query: 'turns\\(' },
        ...{ path: `${tidepool.path}\\src`, elapsedMs: 90 },
      }),
      thought(1, 'The table asks for the turns alone. A curve needs what lies between them.'),
      note(2, 'The readings hold the turns alone, so the curve follows a cosine between two.'),
      edit('edit1', 'lib\\tide.ts'),
      edit('write1', 'lib\\TideChart.svelte'),
      run('test1', 'npm run test -- tide', { detail: 'Run the tide’s tests' }),
      words(explained),
    ],
    '2026-12-21T16:11:00Z',
    {
      durationMs: 754000,
      fileChanges: {
        revision: 1,
        edits: [
          changed(
            'edit1',
            'lib\\tide.ts',
            'modified',
            hunk(18, [
              ' export type Turn = { at: number; height: number };',
              '-export const turns = (station: Station) => station.turns;',
              '+export const turns = (station: Station, day: Day) =>',
              '+  station.turns.filter((turn) => isOn(turn.at, day));',
              ' ',
            ]),
          ),
          changed('write1', 'lib\\TideChart.svelte', 'added', hunk(1, drawing)),
        ],
      },
      usage: {
        ...{ revision: 1, scope: 'reply', input: 48200, cachedInput: 41000, output: 5200 },
        ...{ contextInput: 61400, contextWindow: 400000, model: 'claude-opus-5-6', costUsd: 0.62 },
      },
    },
  ),
  user('Good. How does it look beside the old page?', '13:02'),
  reply(
    OPUS,
    [
      note(1, 'Both pages open at the same hour of the same harbour.'),
      run('shot1', 'npm run shots -- porto-novo', { detail: 'Picture both pages' }),
      words(pictured),
    ],
    '13:03',
    {
      ...{ durationMs: 98000, runId: shownRun },
      sentFiles: [
        group(
          'pair',
          shownRun,
          [
            image('before.png', 300000, 1000, 700, { label: 'Before' }),
            image('after.png', 310000, 1000, 700, { label: 'After' }),
          ],
          { compare: true, caption: 'Porto Novo at three in the afternoon' },
        ),
        group('gallery', shownRun, [
          image('porto-novo.png', 410000, 1200, 800),
          image('ilha-do-farol.png', 380000, 600, 1200),
          image('nothing-yet.png', 9300, 800, 800),
          image('barra-grande.png', 350000, 1600, 600),
          image('narrow.png', 300000, 900, 700),
        ]),
      ],
      questions: [
        {
          ...{ id: answered, revision: 2, status: 'answered' },
          questions: [
            {
              ...{ id: 'units', header: 'Units', multiSelect: false },
              question: 'Which units should the chart begin with?',
              options: [
                { label: 'Metres', description: 'As the tables are' },
                { label: 'Feet', description: 'As the old page was' },
              ],
            },
          ],
          response: {
            requestId: answered,
            answers: [{ id: 'units', values: ['Metres'] }],
            skipped: false,
          },
        },
      ],
    },
  ),
  user('Write the release notes as a page I can send around.', '14:20'),
  reply(
    OPUS,
    [
      note(1, 'I’ll write it as a page, with both pictures in it.'),
      edit('write2', 'notes\\release.html'),
      words(written),
    ],
    '14:21',
    {
      ...{ durationMs: 131000, runId: steerRun },
      steering: [
        { id: steered, runId: steerRun, sequence: 1, text: 'Leave the prices out of it.' },
      ],
      steeringPlaces: [{ id: steered, after: 1, at: at('14:22') }],
      // Its page is a sample of the panels' scenes (samples/artifact.html), which the scenes put here.
      artifacts: [
        {
          ...{ id: 'notes', revision: 1, title: 'Release notes', language: 'html' },
          source: '$sample:artifact.html',
        },
      ],
      compactions: [
        {
          ...{ id: 'k1', revision: 2, status: 'complete', trigger: 'auto' },
          ...{ preTokens: 368200, after: 1 },
        },
      ],
    },
  ),
  user('Now show the wind under the tide, on the same hours.', '14:52'),
  reply(
    OPUS,
    [
      note(1, 'The wind comes hourly, the tide by its turns. I’ll put both on one line of hours.'),
      read(1, 'lib\\wind.ts'),
      read(2, 'lib\\TideChart.svelte'),
      edit('edit3', 'lib\\TideChart.svelte'),
      run('git1', 'git diff --stat', { output: { lines: 3, bytes: 120, exitCode: 0 } }),
      note(2, 'The hours line up. Two sub-agents check the harbours without wind while I test.'),
      call({
        ...{ id: 'claude:agents', name: 'Sub-agents', category: 'agent', status: 'running' },
        revision: 4,
        agents: [
          {
            ...{ id: 'gaps', name: 'Look for gaps in the wind', status: 'running' },
            ...{ task: 'Find the harbours whose readings of the wind have gaps.', startMs: 61000 },
            ...{ model: 'claude-sonnet-5-6', reasoning: 'high' },
            messages: [{ id: 'm1', text: 'Two harbours have none at night.', complete: true }],
          },
          {
            ...{ id: 'shots', name: 'Picture the narrow page', status: 'running' },
            ...{ background: true, startMs: 82000, model: 'claude-haiku-5-5' },
          },
          { id: 'docs', name: 'Check the docs', status: 'complete', elapsedMs: 21000 },
        ],
      }),
      call({
        ...{ id: 'child1', name: 'Read', operation: 'read', path: src('lib\\stations.ts') },
        parentId: 'gaps',
      }),
      run('serve1', 'npm run dev', {
        ...{ status: 'running', background: true, elapsedMs: 212000, output: undefined },
        detail: 'Start the dev server',
      }),
      run('test2', 'npm run test -- wind tide', {
        ...{ status: 'running', detail: 'Run both charts’ tests', elapsedMs: 38000 },
        output: undefined,
      }),
    ],
    '14:55',
    {
      ...{ status: 'running', durationMs: undefined },
      plan: { revision: 3, steps: steps('complete', 'complete', 'running') },
      fileChanges: {
        revision: 1,
        edits: [
          changed(
            'edit3',
            'lib\\TideChart.svelte',
            'modified',
            hunk(7, [
              ' <svg viewBox="0 0 720 220" role="img" aria-label="Tide of the day">',
              '-  <path d={curve(points)} />',
              '+  <path class="tide" d={curve(points)} />',
              '+  <Wind {station} {day} top={180} />',
              ' </svg>',
            ]),
          ),
        ],
      },
      usage: {
        ...{ revision: 2, scope: 'reply', input: 92400, cachedInput: 88000, output: 3100 },
        ...{ contextInput: 141800, contextWindow: 400000, model: 'claude-opus-5-6' },
      },
    },
  ),
]);

const choosing = chat(ASKS, 'Which map to draw the harbours on', FABLE, tidepool, [
  user('The harbours need a map. Which tiles would you take?', '14:44'),
  reply(
    FABLE,
    [
      note(1, 'I compared what each costs and where its data comes from.'),
      call({
        ...{ id: 'web1', name: 'Web search', category: 'search', query: 'coastal map tiles' },
        elapsedMs: 2100,
      }),
      words(
        'Three would do. They differ in what they show of the coast, and in what they ask of a page that uses them.',
      ),
    ],
    '14:45',
    {
      ...{ status: 'running', durationMs: undefined, executionLabel: 'Work · Desktop / Windows' },
      questions: [
        {
          ...{ id: uuid(), revision: 1, status: 'pending' },
          questions: [
            {
              ...{ id: 'tiles', header: 'Tiles', question: 'Which tiles should the map use?' },
              options: [
                {
                  label: 'Our own drawing',
                  description:
                    'The coast alone, in the page’s colors. Nothing to load from others.',
                },
                {
                  label: 'Open sea charts',
                  description: 'Depths and marks, kept up by sailors. Asks for a credit line.',
                },
                { label: 'Satellite', description: 'Photos of the coast, billed by the view.' },
              ],
              multiSelect: false,
            },
          ],
        },
      ],
    },
  ),
]);

const plan = `# Open Lantern without a connection

## Summary

Keep the shell and the last week’s pages, and say how old they are.

## Steps

1. Keep the shell as it is built, by its version.
2. Keep each page as it is read, for a week.
3. Tell the age of what shows while there is no connection.

## Test plan

- Open it, take the network away, and open it again.
- Change the version while it is offline.`;
const planning = chat(
  PLANS,
  'Plan the offline mode',
  ASTRA,
  lantern,
  [
    user('Lantern should open without a connection. How would you do it?', '14:12'),
    reply(
      ASTRA,
      [
        read(1, 'service-worker.ts'),
        words('Nothing is changed yet. This is what I would do, in the order I would do it.'),
      ],
      '14:13',
      {
        durationMs: 187000,
        proposedPlans: [{ id: 'plan1', revision: 2, complete: true, truncated: false, text: plan }],
      },
    ),
  ],
  { settings: { ...ASTRA[0], planMode: true } },
);

const failing = {
  ...{ status: 'error', durationMs: 60 * 60000 },
  error: "You've hit your session limit · resets 4pm (UTC)",
  usageLimit: { revision: 1, text: "You've hit your session limit · resets 4pm (UTC)" },
  autoContinue: { at: at('16:01'), changedAt: at('14:00') },
};
const running = { status: 'running', blocks: [], durationMs: undefined };
const away = { archived: true };

/** What History holds: some chats of each of the last weeks' days. */
const past = [
  ['Round the heights to a centimetre', OPUS, tidepool],
  ['Why the page jumps as fonts load', ASTRA, tidepool],
  ['A shorter name for the harbours page', SONNET, undefined],
  ['Read the buoys over the radio', HAIKU, buoys],
  ['Light theme for the lantern', FABLE, lantern],
  ['Certificates of the harbour site', REMOTE, site],
  ['Tests that wait for the tide', SOL, tidepool],
  ['What is a neap tide?', NEON, undefined],
  ['Sort the stations from north to south', OPUS, tidepool],
  ['Print the week on one sheet', ASTRA, lantern],
  ['Drop the old API', OPUS, buoys],
];
const history = Array.from({ length: 44 }, (_, n) => {
  const [title, uses, location] = past[(n * 5) % past.length];
  // Two or three a day, back into the start of the month.
  const time = new Date(ms('2026-12-22T07:10:00Z') - n * 9.5 * 3600_000).toISOString();
  return short(200 + n, title, uses, location, time, {}, away);
});

const conversations = [
  long,
  choosing,
  planning,
  short(4, 'Bring the readings of the buoys in', HAIKU, buoys, '14:31', running),
  short(5, 'Keep the last station on the phone', SONNET, tidepool, '14:05', failing),
  short(6, 'Read the forecast twice a day', ASTRA, tidepool, '13:44'),
  short(7, 'Names of the islands in both languages', NEON, undefined, '13:20'),
  short(8, 'Make the lantern’s icon', FABLE, lantern, '12:58'),
  short(9, 'Move the site to the new server', REMOTE, site, '12:10'),
  short(10, 'Review the chart’s code', SOL, tidepool, '14:50', running, {
    startedBy: { chatId: id(WHOLE) },
  }),
  short(11, 'What is left before 2.0', OPUS, tidepool, '09:15'),
  ...history,
];
conversations.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));

const signedIn = (provider, account = 'me@example.com') => ({
  ...{ id: provider, installed: true, version: '2.1.340', auth: 'ready', detail: 'Signed in' },
  ...{ location: 'Windows', account },
});
const limits = (provider, connectionId, five, week) => ({
  ...{ provider, connectionId, checkedAt: ms('14:59') / 1000, context: null, detail: 'Fixture' },
  credits: null,
  windows: [
    ['five_hour', '5-hour', five, '17:12', 300],
    ['seven_day', 'Weekly', week, '2026-12-25T00:36:00Z', 10080],
  ].map(([name, label, usedPercent, resets, windowMinutes]) => ({
    ...{ id: name, label, usedPercent, resetsAt: ms(resets) / 1000, windowMinutes },
    ...{ model: null, bucket: provider },
  })),
});
const levels = ['low', 'medium', 'high', 'xhigh', 'max'];
const model = (name, title, more = {}) => ({
  ...{ id: name, name: title, reasoningLevels: levels, defaultReasoning: 'medium' },
  ...{ contextWindow: 400000, contextSource: 'Reported by the CLI', ...more },
});
const claude = [
  model('', 'CLI default · Opus 5.6', { fastMode: true }),
  model('opus', 'Opus 5.6', { fastMode: true }),
  model('fable', 'Fable 5.5'),
  model('sonnet', 'Sonnet 5.6'),
  model('haiku', 'Haiku 5.5', { reasoningLevels: [] }),
];
const codex = [
  model('', 'CLI default · GPT-6.3 Astra', { fastMode: true, persistent: true }),
  model('gpt-6.3-astra', 'GPT-6.3 Astra', { fastMode: true, persistent: true }),
  model('gpt-5.6-sol', 'GPT-5.6 Sol'),
];

/** The replies that run, which the window follows. */
const live = conversations.flatMap(({ id: conversationId, messages }) =>
  messages
    .filter(({ status, runId }) => status === 'running' && runId)
    .map(({ runId }) => ({ runId, conversationId, job: false, ended: false, seq: 0 })),
);

write('whole.json', {
  version: 3,
  installation: { id: WIN, computerId: PC, name: 'Desktop', platform: 'windows' },
  fleet: {
    computers: [
      { id: PC, name: 'Desktop' },
      { id: VPS, name: 'Harbour server' },
    ],
    environments: [
      { id: WIN, computerId: PC, name: 'Windows', platform: 'windows' },
      {
        ...{ id: WSL, computerId: PC, name: 'WSL · Ubuntu', platform: 'wsl' },
        ...{ distribution: 'Ubuntu', discoveredOn: WIN },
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
    reasoningByProvider: { claude: { opus: 'high' } },
    connectionByProvider: { claude: cPersonal, codex: cCodex },
    recentLocations: [tidepool, lantern],
  },
  accountColors: [
    { accountId: PERSONAL, color: 'orange' },
    { accountId: CODEX, color: 'teal' },
    { accountId: WORK, color: 'violet' },
    { accountId: GEMINI, color: 'blue' },
  ],
  folderIcons: [
    [tidepool, 'sailboat'],
    [lantern, 'lamp'],
    [buoys, 'anchor'],
    [site, 'globe'],
  ].map(([{ environmentId, path }, icon]) => ({
    ...{ environmentId, path, icon, chosenAt: at('2026-12-20T09:00:00Z') },
  })),
  pins: [{ conversationId: id(11), at: at('09:20') }],
  appSessions: [
    { id: id(951), environmentId: WIN, startedAt: at('2026-12-12T08:00:00Z') },
    { id: id(952), environmentId: WIN, startedAt: at('2026-12-19T09:30:00Z') },
    { id: id(953), environmentId: WIN, startedAt: at('07:45') },
  ],
  conversations,
  accounts: {
    clis: [signedIn('claude'), signedIn('codex'), signedIn('gemini')],
    statuses: {
      [cPersonal]: signedIn('claude'),
      [cCodex]: signedIn('codex'),
      [cWork]: signedIn('claude', 'work@example.com'),
      [cGemini]: signedIn('gemini'),
      [cWsl]: signedIn('claude'),
    },
    usage: {
      [cPersonal]: limits('claude', cPersonal, 34, 58),
      [cCodex]: limits('codex', cCodex, 12, 41),
      [cWork]: limits('claude', cWork, 71, 22),
    },
  },
  // The images of its messages, by what names their bytes: samples of the viewers' scenes (shown.mjs),
  // as those its calls showed are by the names of the calls.
  images: { ['a'.repeat(64)]: 'before-0' },
  answers: {
    live_runs: live,
    // What the agent is given, and what the computer was reserved for: those of their own scenes.
    ...known('context.json').context.answers,
    pc_history: known('reservations-window.json').past.history,
    resource_usage: {
      ...{ at: ms('15:00'), cores: 32, cpu: { total: 38.4, studio: 21.6 } },
      memory: { total: 64 * 2 ** 30, used: 41.2 * 2 ** 30, studio: 11.5 * 2 ** 30 },
      gpu: { total: 12.2, studio: 6.1 },
    },
    shutdown_watch: { armed: false, running: [] },
    manage_repository: {
      ...{ repository: true, current: 'main', default: 'main' },
      branches: [{ name: 'main' }, { name: 'wind' }],
    },
    list_models: { claude, codex },
  },
});

const around = {
  sidebar: '.sidebar',
  modes: '.sidebar-modes',
  search: '.sidebar .search',
  scopes: '.conversation-tabs',
  tools: '.sidebar-tools',
};
const inside = {
  chat: '#chat-area',
  toolbar: '.chat-toolbar',
  messages: '.chat-scroll',
  composer: '.composer',
  'composer-row': '.composer-bottom',
};
const buttons = {
  'tab-history': '#conversation-tab-history',
  context: '[aria-label="Model context"]',
  'reservations-gauge': '.pc-button',
  'resources-meters': '.resource-tracker, .resource-compact',
};
/** The first of the sub-agents at work, the button that has the artifact's page beside the chat, and an
 * image of the gallery a call sent. */
const works = ({ tool }) => tool?.agents.some(({ status }) => status === 'running');
const runs = long.messages.find(({ status, blocks }) => status === 'running' && blocks.some(works));
const [first] = runs.blocks
  .find(works)
  .tool.agents.filter(({ status }) => status === 'running');
const agent = `agent:${id(WHOLE)}:${runs.id}:${first.id}`;
const side = `${long.messages.find(({ artifacts }) => artifacts).id}/artifact/notes/side`;
const sent = long.messages.find(({ sentFiles }) => sentFiles).id;
const tile = `${sent}/${shownRun}/gallery/0/0/row 1/tile 0/open`;
/** A window as a user has it open, all of whose picture is compared. */
const seen = (more) => ({
  ...{ app: 'whole', size: [1380, 900], whole: true, samples: true },
  measures: { ...around, ...inside },
  shots: { rest: [] },
  ...more,
});
const talk = (n, more) => seen({ place: id(n), ...more });
const page = (name, app, more) => seen({ app, place: name, measures: around, ...more });
const SMALL = { size: [840, 640], window: [840, 640] };
const LARGE = { size: [1920, 1200] };
/** Up the long chat, a screen at a time. */
const reading = Object.fromEntries(
  [6, 12, 18, 24, 30, 36].map((notches) => [`up-${notches}`, [['wheel', 'messages', -notches]]]),
);
const top = [['wheel', 'messages', -90]];
writeScenes('whole', {
  'whole-chat': talk(WHOLE, { shots: { rest: [], ...reading, top } }),
  'whole-question': talk(ASKS),
  'whole-plan': talk(PLANS),
  'whole-new': seen({ beyond: ['messages'] }),
  'whole-history': talk(WHOLE, {
    measures: { ...around, ...buttons },
    shots: {
      rest: [['click', 'tab-history'], ['away']],
      down: [['click', 'tab-history'], ['wheel', 'sidebar', 8], ['away']],
    },
  }),
  // What opens beside it or over it: a sub-agent, an artifact's page and an image.
  'whole-beside': talk(WHOLE, {
    measures: {
      ...{ ...around, ...inside },
      [agent]: `[data-order="${id(WHOLE)}"] .subchats li:first-child button`,
      'subagent-panel': '.subagent-panel',
      'subagent-panel/close': '.subagent-panel [aria-label="Close sub-agent"]',
      [side]: '.artifact-side',
      'artifact-viewer': '#artifact-viewer',
      'artifact-viewer/close': '#artifact-viewer [aria-label="Close artifact"]',
    },
    differs: [
      {
        why: 'a page shows with a browser, which a picture has none of',
        ...{ shots: ['artifact'], at: [1120, 512, 32, 32] },
      },
    ],
    shots: {
      subagent: [['click', agent], ['away']],
      artifact: [['click', side], ['away']],
    },
  }),
  // All its agent started, in the list of the toolbar.
  'whole-sub-chats': talk(WHOLE, {
    measures: {
      ...{ ...around, toolbar: '.chat-toolbar' },
      'sub-chats': '.toolbar-actions .picker-trigger',
      'sub-chats/popover': '.toolbar-actions .picker-popover',
      'group:Chats': '.option-group:first-child',
      [`sub-chats/options/chat:${id(10)}`]: '.option-group:first-child + .picker-option',
      'group:Sub-agents': '.option-group:not(:first-child)',
    },
    shots: {
      rest: [['click', 'sub-chats'], ['away']],
      found: [['click', 'sub-chats'], ['type', 'the'], ['away']],
    },
  }),
  'whole-image': talk(WHOLE, {
    measures: { ...around, [tile]: '.gallery-row:nth-child(2) .gallery-tile:first-child button' },
    shots: {
      rest: [['wheel', 'messages', -7], ['click', tile], ['away']],
    },
  }),
  'whole-dialogs': talk(WHOLE, {
    measures: { ...around, ...buttons },
    shots: {
      context: [['click', 'context'], ['away']],
      reservations: [['click', 'reservations-gauge'], ['away']],
      resources: [['click', 'resources-meters'], ['away']],
    },
  }),
  'whole-connections': page('connections', 'connections'),
  'whole-settings': page('settings', 'settings'),
  'whole-costs': page('costs', 'usage'),
  'small-chat': talk(WHOLE, { ...SMALL, shots: { rest: [], up: [['wheel', 'messages', -8]] } }),
  'small-question': talk(ASKS, SMALL),
  'small-new': seen({ ...SMALL, beyond: ['messages'] }),
  'small-connections': page('connections', 'connections', SMALL),
  'small-settings': page('settings', 'settings', SMALL),
  'small-costs': page('costs', 'usage', SMALL),
  'large-chat': talk(WHOLE, { ...LARGE, shots: { rest: [], up: [['wheel', 'messages', -14]] } }),
  // High enough for the sidebar's list to fit, which beside one that scrolls puts 1.x's chat on a layer.
  'chat-at-100': talk(WHOLE, {
    scale: 1,
    size: [1380, 1000],
    shots: { rest: [], up: [['wheel', 'messages', -12]] },
  }),
  'chat-at-125': talk(WHOLE, {
    scale: 1.25,
    size: [1380, 1000],
    shots: { rest: [], up: [['wheel', 'messages', -12]] },
  }),
  'chat-at-200': talk(WHOLE, { scale: 2, shots: { rest: [], up: [['wheel', 'messages', -12]] } }),
  'chat-larger': talk(WHOLE, {
    look: { sizes: { interface: 16, chat: 17, code: 14 } },
    shots: { rest: [], up: [['wheel', 'messages', -14]] },
  }),
  'chat-in-another-theme': talk(WHOLE, {
    look: { themes: { dark: 'tokyo-night', light: 'sepia' } },
    shots: { rest: [], up: [['wheel', 'messages', -12]] },
  }),
  'chat-in-own-fonts': talk(WHOLE, {
    look: { fonts: { interface: 'Segoe UI', chat: 'Georgia', code: 'Consolas' } },
    shots: { rest: [], up: [['wheel', 'messages', -12]] },
  }),
});
