// The sample world: invented projects and chats, but as many accounts, agents, computers and limits as are registered in
// Agent Studio today, with the same colors and stand-in names of the same shape.

const PLACES = {
  win: { name: 'Desktop', note: 'Windows', icon: 'laptop', here: true },
  wsl: { name: 'WSL · Ubuntu', note: 'Ubuntu', icon: 'server' },
  vps: { name: 'VPS', note: 'Linux', icon: 'server' },
};
const PROJECTS = [
  { id: 'tidepool', name: 'tidepool', icon: 'sailboat', on: 'win', path: 'C:\\Projects\\tidepool' },
  { id: 'lantern', name: 'lantern', icon: 'lamp', on: 'win', path: 'C:\\Projects\\lantern' },
  { id: 'logbook', name: 'logbook', icon: 'book-open', on: 'win', path: 'C:\\Projects\\logbook' },
  { id: 'buoys', name: 'buoys', icon: 'anchor', on: 'wsl', path: '/home/me/buoys' },
  { id: 'harbour', name: 'harbour', icon: 'globe', on: 'vps', path: '/srv/harbour' },
  { id: '', name: 'No folder', icon: 'message-circle', on: 'win', path: '' },
];
const projectOf = (id) => PROJECTS.find((p) => p.id === id) || PROJECTS[PROJECTS.length - 1];
const pcOf = (id) => { const p = PLACES[projectOf(id).on]; return p.here ? '' : p.name; };

const HUE = { red: '#fb8276', orange: '#fca864', yellow: '#eed469', green: '#7cdd93', teal: '#5fd3cf', blue: '#71b2fb', violet: '#aa94fd', pink: '#f79cd0', brown: '#c5a482', gray: '#abb1be' };
// name, agent, color, where it is signed in, used: weekly, Fable weekly, 5-hour, 30-day; when the week starts again.
const ACCOUNTS = Object.fromEntries([
  ['a1', 'harbor.keeper.dev', 'Claude', 'yellow', 'win wsl', { week: 63, fable: 88 }, 'Sat 09:00'],
  ['a2', 'harbor.games.dev', 'Claude', 'orange', 'win wsl', { week: 34, fable: 41 }, 'Fri 10:00'],
  ['a3', 'harborkeeperb', 'Claude', 'violet', 'win wsl', { week: 78, fable: 100 }, 'Thu 14:00'],
  ['a4', 'hkeepb', 'Claude', 'red', 'win wsl', { week: 12, fable: 9 }, 'Tue 21:00'],
  ['a5', 'team@northwind.example', 'Claude', 'green', 'win wsl', { h5: 46, week: 51, fable: 22 }, 'Mon 08:00'],
  ['c1', 'harbor.keeper.dev', 'Codex', 'teal', 'win wsl', { week: 44 }, 'Sun 18:00'],
  ['c2', 'harbor.games.dev', 'Codex', 'pink', 'win wsl', { month: 71 }, 'Jan 9'],
  ['c3', 'harborkeeperb', 'Codex', 'brown', 'win wsl', { week: 18 }, 'Wed 07:00'],
  ['g1', 'Gemini CLI login', 'Gemini', 'blue', 'win', { week: 26 }, 'Mon 00:00'],
  ['a6', 'Claude CLI login', 'Claude', 'blue', 'wsl', { week: 5, fable: 0 }, 'Tue 12:00'],
  ['a7', 'harborkeeperb', 'Claude', 'red', 'wsl', { week: 91, fable: 64 }, 'Fri 16:00'],
  ['a8', 'hkeepb', 'Claude', 'green', 'wsl', { week: 27, fable: 55 }, 'Sat 20:00'],
  ['a9', 'Claude CLI login', 'Claude', 'gray', 'wsl', { week: 40, fable: 12 }, 'Sun 06:00'],
  ['a10', 'Northwind', 'Claude', 'gray', 'wsl', { h5: 100, week: 66, fable: 73 }, 'Mon 08:00'],
  ['a11', 'Northwind 2', 'Claude', 'pink', 'wsl', { h5: 8, week: 19, fable: 4 }, 'Mon 08:00'],
  ['c4', 'Codex CLI login', 'Codex', 'violet', 'wsl', { month: 9 }, 'Jan 17'],
  ['a12', 'harbor.games.dev', 'Claude', 'brown', 'vps', { week: 30, fable: 17 }, 'Fri 10:00'],
  ['a13', 'Northwind', 'Claude', 'green', 'vps', { h5: 31, week: 48, fable: 39 }, 'Mon 08:00'],
  ['c5', 'Codex CLI login', 'Codex', 'red', 'vps', { week: 3 }, 'Wed 13:00'],
  ['g2', 'Gemini CLI login', 'Gemini', 'orange', 'vps', { week: 0 }, 'Mon 00:00'],
  ['a14', 'harbor.games.dev', 'Claude', 'teal', '', {}, ''],
  ['a15', 'Claude CLI login', 'Claude', 'violet', '', {}, ''],
  ['a16', 'Claude CLI login', 'Claude', 'pink', '', {}, ''],
].map(([id, name, agent, hue, on, used, reset]) => [id, { id, name, agent, hue, color: HUE[hue], on: on ? on.split(' ') : [], used, reset, share: 'This computer’s context', pool: !!on }]));
const LIMIT_NAMES = { h5: '5-hour', week: 'Weekly', fable: 'Fable weekly', month: '30-day' };
const WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
/** The minutes until a moment as the window writes one: it is Thursday, 24 December, 11:58. */
const until = (text) => { const [day, at] = text.split(' '), of = (clock) => { const [h, m] = clock.split(':').map(Number); return h * 60 + m - 718; }; if (!at) return of(day); if (day === 'Jan') return (7 + +at) * 1440 + of('09:00'); const left = ((WEEKDAYS.indexOf(day) - 4 + 7) % 7) * 1440 + of(at); return left > 0 ? left : left + 7 * 1440; };
/** What is expected of a limit by now: of a week the shares of its days with today's, each ending at the hour of its reset, and of five hours the time that is gone. */
const expected = (k, reset) => { const left = until(reset); if (k === 'h5') { const gone = ((300 - left) / 300) * 100; return { from: gone - 5, to: gone, most: gone + 5 }; } const n = k === 'month' ? 30 : 7, days = Math.ceil(left / 1440); return { from: ((n - days) / n) * 100, to: ((n - days + 1) / n) * 100, most: ((n - days + 1) / n) * 100, days }; };
/** The limits an account reports, each with what is expected of it by now; an account shows no limit it does not report. */
const limitsOf = (a, model) => ['h5', 'week', 'fable', 'month'].filter((k) => a.used[k] !== undefined && (k !== 'fable' || !model || model === 'fable')).map((k) => { const reset = k === 'h5' ? (a.used.h5 < 100 ? '14:30' : '15:10') : a.reset; return { id: k, name: LIMIT_NAMES[k], used: a.used[k], reset, ...expected(k, reset) }; });
/** How one stands: by the whole numbers one reads, but for five hours, which have five points to either side. */
const stands = (l) => { const r = l.id === 'h5' ? (v) => v : Math.round; return l.used >= 100 ? 'bad' : r(l.used) > r(l.most) ? 'warn' : r(l.used) < r(l.from) ? 'good' : 'even'; };
const offBy = (l) => { const t = stands(l), n = Math.max(1, Math.abs(Math.round(l.used) - Math.round(l.to))); return t === 'bad' ? 'used up' : t === 'even' ? 'on pace' : `${n}% ${t === 'warn' ? 'over' : 'under'}`; }, pacedBy = (l) => offBy(l) + (/over|under/.test(offBy(l)) ? ' pace' : '');
/** The end of today's part of a week, or now. */
const byWhen = (l) => (!l.days ? 'by now' : l.id === 'month' ? `by Fri 09:00` : `by ${WEEKDAYS[(WEEKDAYS.indexOf(l.reset.slice(0, 3)) - (l.days - 1) + 14) % 7]} ${l.reset.slice(4)}`);
const inWords = (l) => (l.used >= 100 ? `Used up. Resets ${l.reset}.` : `${Math.round(l.used)}% used, ${Math.round(l.to)}% expected ${byWhen(l)}, ${pacedBy(l)}. Resets ${l.reset}.`);
/** The limit that would stop it first. */
const tightest = (a, model) => limitsOf(a, model).reduce((x, y) => (y.used > (x?.used ?? -1) ? y : x), null);
const accountsAt = (place, agent) => Object.values(ACCOUNTS).filter((a) => a.on.includes(place) && (!agent || a.agent === agent));
const leastUsed = (place, agent, model) => accountsAt(place, agent).filter((a) => a.pool).sort((x, y) => (tightest(x, model)?.used ?? 0) - (tightest(y, model)?.used ?? 0))[0];

const C = ['Default', 'Low', 'Medium', 'High', 'Extra high', 'Max'], X = ['Default', 'Low', 'Medium', 'High', 'Extra high', 'Persistent'];
const MODELS = {
  opus: { name: 'Opus 5.6', v: '5.6', agent: 'Claude', levels: C, fast: true }, fable: { name: 'Fable 5.5', v: '5.5', agent: 'Claude', levels: C },
  sonnet: { name: 'Sonnet 5.6', v: '5.6', agent: 'Claude', levels: C, fast: true }, haiku: { name: 'Haiku 5.5', v: '5.5', agent: 'Claude', levels: ['Default', 'Low', 'Medium', 'High'] },
  astra: { name: 'Astra 6.3', v: '6.3', agent: 'Codex', levels: X, fast: true }, sol: { name: 'Sol 6.2', v: '6.2', agent: 'Codex', levels: X.slice(0, 5), fast: true }, luna: { name: 'Luna 6', v: '6', agent: 'Codex', levels: X.slice(0, 4) }, terra: { name: 'Terra 6.1', v: '6.1', agent: 'Codex', levels: X.slice(0, 4) },
  neon: { name: 'Neon 4', v: '4', agent: 'Gemini', levels: ['Default', 'Low', 'High'] }, carbon: { name: 'Carbon 4', v: '4', agent: 'Gemini', levels: ['Default', 'Low', 'High'] }, hydrogen: { name: 'Hydrogen 4', v: '4', agent: 'Gemini', levels: ['Default', 'Low', 'High'] },
};
const modelsOf = (agent) => Object.keys(MODELS).filter((m) => MODELS[m].agent === agent);
/** Six places for reasoning, the same for every model, so that a step stands where it stood when the model changes. */
const STEPS_OF = ['Default', 'Low', 'Medium', 'High', 'Extra high', 'Max'], stepOf = (l) => (l === 'Persistent' ? 5 : STEPS_OF.indexOf(l));
/** What was wanted, or the nearest this model has. */
const levelFor = (m, want) => { const all = MODELS[m].levels; if (all.includes(want)) return want; const at = stepOf(want); return all.filter((l) => l !== 'Persistent' && l !== 'Default').sort((a, b) => Math.abs(stepOf(a) - at) - Math.abs(stepOf(b) - at) || stepOf(b) - stepOf(a))[0]; };
const useModel = (e, m) => { e.want ??= e.lvl; e.m = m; e.lvl = levelFor(m, e.want); };

const FILES = {
  tidepool: ['src/lib/TideChart.svelte', 'src/lib/Wind.svelte', 'src/lib/tide.ts', 'src/lib/stations.ts', 'src/routes/harbour/+page.svelte', 'tests/chart.test.ts', 'README.md'],
  lantern: ['src/light.rs', 'src/offline.rs', 'assets/icon.svg', 'assets/lantern.glb', 'tests/offline.rs', 'Cargo.toml'],
  logbook: ['export/pdf.ts', 'export/csv.ts', 'src/entry.ts', 'src/week.svelte', 'tests/export.test.ts'],
  buoys: ['importer/read.rs', 'importer/radio.rs', 'data/readings.csv', 'tests/import.rs'],
  harbour: ['nginx.conf', 'deploy/site.sh', 'site/index.html', 'deploy/keys.md'],
  '': ['notes.md'],
};

// ---------- what chats have made ----------
const RESULTS = {
  notes: { kind: 'page', name: 'Release notes', when: '11:21', v: 2 }, tides: { kind: 'page', name: 'Tides of the week', when: 'now', v: 1 }, mapview: { kind: 'page', name: 'Harbours on the map', when: 'now', v: 1 }, week: { kind: 'page', name: 'The week on one sheet', when: 'Mon', v: 3 },
  before: { kind: 'picture', name: 'Before', sky: 0, size: '1000 × 700', when: '11:14' }, after: { kind: 'picture', name: 'After', sky: 1, size: '1000 × 700', when: '11:14' }, novo: { kind: 'picture', name: 'Porto Novo', sky: 2, size: '1600 × 1000', when: '11:15' }, farol: { kind: 'picture', name: 'Ilha do Farol', sky: 3, size: '1600 × 1000', when: '11:15' }, noon: { kind: 'picture', name: 'Both charts at noon', chart: true, size: '1440 × 900', when: 'now' },
  iconA: { kind: 'picture', name: 'Flat', lamp: 0, size: '512 × 512', when: 'now' }, iconB: { kind: 'picture', name: 'With glow', lamp: 1, size: '512 × 512', when: 'now' }, iconC: { kind: 'picture', name: 'Night', lamp: 2, size: '512 × 512', when: 'now' },
  lantern: { kind: 'model', name: 'lantern.glb', size: '2.1 MB', when: '10:02' }, stations: { kind: 'table', name: 'stations.csv', size: '3 rows', when: '11:09', rows: [['Station', 'High', 'Low', 'Range'], ['Porto Novo', '04:12', '10:21', '2.4 m'], ['Ilha do Farol', '04:31', '10:44', '1.9 m'], ['Barra Grande', '05:02', '11:13', '3.1 m']] },
  readings: { kind: 'table', name: 'readings.csv', size: '1,204 rows', when: 'now', rows: [['Buoy', 'Time', 'Wind', 'Wave'], ...Array.from({ length: 24 }, (_, i) => ['B' + (1 + (i % 4)), `${String(i).padStart(2, '0')}:00`, (4 + ((i * 7) % 9) + 0.4).toFixed(1) + ' m/s', (0.6 + ((i * 3) % 7) / 10).toFixed(1) + ' m'])] }, islands: { kind: 'table', name: 'islands.xlsx', size: '14 rows', when: '10:40', rows: [['Name', 'English', 'Sources'], ['Ilha do Farol', 'Lighthouse Island', '3'], ['Ilha das Garças', 'Heron Island', '2'], ['Pedra Alta', 'High Rock', '3'], ['Ilha Rasa', 'Shallow Island', '1']] },
  plan: { kind: 'document', name: 'offline.md', size: '2 KB', when: '10:58', text: ['# Working without a network', 'The lantern keeps the last readings and says how old they are.', '## Steps', '- Keep the last readings on the phone', '- Say how old they are', '- Send what was changed once online'] }, horn: { kind: 'sound', name: 'horn.wav', size: '4 s', when: '09:12' },
};

const PRS = {
  214: { id: 214, title: 'Show the wind under the tide', branch: 'wind-under-tide', into: 'main', state: 'open', add: 142, del: 18, when: 'now', chat: 'tide', body: 'The wind of each hour stands under the tide, on the same line of hours. Stations without wind say so.', checks: [['Types', 'ok', 14], ['Unit tests', 'run', 31], ['Browser tests', 'wait', 95], ['Preview', 'wait', 40]], commits: ['Draw the wind under the tide', 'Keep both charts in step', 'Mend the tests for the new height'], notes: [] },
  209: { id: 209, title: 'Open the page with a chart', branch: 'tide-chart', into: 'main', state: 'merged', add: 388, del: 61, when: 'Yesterday', chat: 'tide', body: 'The page of a harbour opens with a chart of the day’s tide; the table stays below it.', checks: [['Types', 'ok', 12], ['Unit tests', 'ok', 29], ['Browser tests', 'ok', 88]], commits: ['Draw the curve', 'Mark high and low water'], notes: [['harborkeeperb', 'Reads well. The hours could be larger on a phone.']] },
  87: { id: 87, title: 'Read the forecast twice a day', branch: 'forecast-twice', into: 'main', state: 'open', add: 58, del: 9, when: '11:44', chat: 'forecast', body: 'At 6:00 and at 18:00. Says so when the service does not answer.', checks: [['Types', 'ok', 11], ['Unit tests', 'bad', 27]], commits: ['Read twice a day'], notes: [] },
};

const CHANGES = {
  tide: [
    { path: 'src/lib/TideChart.svelte', add: 2, del: 1, lines: [' <svg viewBox="0 0 720 220" role="img">', '-  <path d={curve(points)} />', '+  <path class="tide" d={curve(points)} />', '+  <Wind {station} {day} top={180} />', ' </svg>'] },
    { path: 'src/lib/Wind.svelte', add: 31, del: 0, fresh: true, lines: ['+<script lang="ts">', "+  import { windAt } from './stations';", '+  let { station, day, top } = $props();', '+  const hours = $derived(windAt(station, day));', '+</script>'] },
    { path: 'tests/chart.test.ts', add: 4, del: 4, lines: [" test('is as high as both charts', () => {", '-  expect(height).toBe(180);', '+  expect(height).toBe(260);', ' });'] },
    { path: 'src/lib/tide.ts', add: 2, del: 1, old: true, lines: [' export type Turn = { at: number; height: number };', '-export const turns = (s: Station) => s.turns;', '+export const turns = (s: Station, day: Day) =>', '+  s.turns.filter((turn) => isOn(turn.at, day));'] },
  ],
};

const TEMPLATES = [
  { id: 't1', name: 'Review a change', text: 'Review {{change}}.\nFocus on {{what matters}}, and show each finding with a failing case.' },
  { id: 't2', name: 'Release notes', text: 'Write the release notes since {{version}} as a page I can send around.' },
  { id: 't3', name: 'Explain it to me', text: 'Explain {{topic}} with one picture and three sentences.' },
];
const SKILLS = [['release-notes', 'Project', 'Writes the notes of a release from its commits', true], ['svg-art', 'User', 'Draws icons and logos in code', true], ['blender', 'User', 'Builds and renders 3D models', true], ['deep-research', 'User', 'Reads many sources and writes a report', true], ['old-deploy', 'User', 'Deploys the way it was done before', false]];
const SERVERS = [['agent_studio', 'Agent Studio', 'Connected', 42], ['linear', 'Project', 'Sign-in needed', 0], ['docs', 'User', 'Connected', 7], ['browser', 'User', 'Connected', 19]];
const PLUGINS = [['review@acme', '1.4.0', true], ['figma@design-tools', '0.9.2', false], ['telemetry@acme', '2.0.1', true]];
const READS = { Instructions: [['CLAUDE.md', 'Project', '14 KB', '3.6K tokens'], ['CLAUDE.md', 'User', '2.3 KB', '600 tokens'], ['chart.md', 'Project rules', '6 KB', 'for src/lib/*Chart*']], Memories: [['tide-readings.md', 'Where the readings come from', '1 KB', ''], ['no-worktrees.md', 'Work in the main folder', '1 KB', '']], Hooks: [['Before a command', 'format.js', 'Project', ''], ['At the end', 'notify.js', 'User', '']] };

const SCREEN_LIST = [
  { id: 'road', name: 'Road to 2.0', icon: 'flag', on: 'win', group: 'tidepool', chat: 'left' }, { id: 'run', name: 'Run tidepool', icon: 'play', on: 'win', group: 'tidepool', chat: 'tide' }, { id: 'status', name: 'Harbours at a glance', icon: 'anchor', on: 'win', group: 'tidepool', chat: 'tide' },
  { id: 'day', name: 'My day', icon: 'calendar-days', on: 'win', group: '', chat: 'left' }, { id: 'space', name: 'Room on the server', icon: 'hard-drive', on: 'vps', group: '', chat: 'server' }, { id: 'parts', name: 'What screens are made of', icon: 'shapes', on: 'win', group: '', chat: '' },
];

// A workflow: its steps with what each is set to, what leads where, and its runs. `gave` is what a step brings in the
// sample runs, one after the other where a run comes by again. A value of another step is written {{step.value}}.
const step_ = (id, k, name, set_ = {}, gave = []) => ({ id, k, name, set: set_, gave: [].concat(gave) });
const FLOWS = [
  { id: 'ship', name: 'Ship a change', about: 'Drafts a change, checks it and asks before it goes out.', on: 'win', auto: true, still: 'another',
    nodes: [
      step_('n1', 'start', 'Start', { by: 'hand', asks: [{ id: 'change', name: 'What to change', kind: 'Long text', first: '' }, { id: 'into', name: 'Into', kind: 'Text', first: 'main' }] }, { change: 'Write the names of the harbours on the map', into: 'main' }),
      step_('n2', 'agent', 'Draft the change', { p: 'tidepool', tree: true, m: 'opus', a: 'least', lvl: 'Max', say: '{{n1.change}}\n\nKeep it small, and try once what you changed.', again: 'same', gives: 'fields', fields: [{ id: 'sum', name: 'In one line', kind: 'Text' }, { id: 'files', name: 'Files', kind: 'List' }] }, { reply: 'The names stand beside each harbour now. Where two would touch, the smaller harbour keeps its name for when you come closer.', sum: 'Names on the map of the harbours', files: ['src/lib/Map.svelte', 'src/lib/stations.ts', 'tests/map.test.ts'] }),
      step_('n3', 'command', 'Run the checks', { on: 'win', p: 'tidepool', shell: 'bash', script: 'npm run check\nnpm test -- --reporter=dot', stop: '30 minutes' }, [{ out: 'svelte-check found 0 errors\n46 passed, 2 failed\nmap.test.ts: names may not touch', code: 1 }, { out: 'svelte-check found 0 errors\n48 passed', code: 0 }]),
      step_('n4', 'if', 'All passed?', { left: 'n3.code', op: 'is', right: '0' }),
      step_('n5', 'message', 'Mend it', { to: 'n2', say: 'The checks failed:\n{{n3.out}}\n\nMend that, and nothing else.', how: 'next', wait: true }, { reply: 'Two names touched at the harbour mouth. They stand one above the other now.' }),
      step_('n6', 'confirm', 'Ship it?', { ask: 'Ship “{{n2.sum}}” into {{n1.into}}?', yes: 'Ship it', no: 'Not now' }),
      step_('n7', 'agent', 'Open the pull request', { p: 'tidepool', m: 'sonnet', a: 'least', lvl: 'High', say: 'Open a pull request into {{n1.into}} with the title “{{n2.sum}}”. Name what changed in {{n2.files}}.', again: 'new', gives: 'text' }, { reply: 'Opened #216 into main. Its checks run.' }),
      step_('n8', 'notify', 'Tell me', { title: '{{n2.sum}}', text: '{{n7.reply}}' }),
    ],
    lines: [['n1', 'n2'], ['n2', 'n3'], ['n3', 'n4'], ['n4', 'n6', 'yes'], ['n4', 'n5', 'no'], ['n5', 'n3'], ['n6', 'n7', 'yes'], ['n7', 'n8']],
    runs: [{ id: 'r9', at: '11:00', state: 'needs', now: 'n6' }, { id: 'r8', at: 'Yesterday 18:40', state: 'done', long: 1310, by: 'tide', ended: -61200, asked: { change: 'Show the tide of a leap day', into: 'main' } }, { id: 'r7', at: 'Yesterday 10:12', state: 'done', long: 980 }, { id: 'r6', at: 'Monday 17:20', state: 'bad', now: 'n2', long: 240, why: 'Its weekly limit was reached' }, ...[1210, 760, 1480, 640, 905].map((long, i) => ({ id: 'r' + (5 - i), at: ['Monday 9:32', 'Sunday 16:05', 'Dec 19, 14:21', 'Dec 18, 11:40', 'Dec 17, 19:03'][i], state: i === 3 ? 'bad' : 'done', now: i === 3 ? 'n3' : undefined, long }))] },
  { id: 'morning', name: 'Check the harbours each morning', about: 'Looks at every station and writes what changed.', on: 'vps', auto: true, still: 'skip',
    nodes: [
      step_('n1', 'start', 'Each morning', { by: 'time', every: 1, unit: 'week', at: '07:00', days: [1, 1, 1, 1, 1, 0, 0], zone: 'This computer’s time' }, { at: 'Thursday 7:00' }),
      step_('n2', 'command', 'List the stations', { on: 'vps', p: 'harbour', shell: 'bash', script: './stations --names', stop: '5 minutes' }, { out: 'Porto Novo\nIlha do Farol\nBarra Grande\nPedra Alta', code: 0 }),
      step_('n3', 'loop', 'Each station', { items: 'n2.out', once: 3 }, { item: 'Pedra Alta', n: 4, all: 'Porto Novo: as yesterday\nIlha do Farol: as yesterday\nBarra Grande: as yesterday\nPedra Alta: changed, no answer since 6:20' }),
      step_('n4', 'agent', 'Look at it', { p: 'harbour', m: 'haiku', a: 'least', lvl: 'High', say: 'Look at the station {{n3.item}} and compare it with yesterday. Answer in one line, with the word “changed” if it did.', again: 'new', gives: 'text' }, { reply: 'Pedra Alta: changed, no answer since 6:20' }),
      step_('n5', 'if', 'Anything new?', { left: 'n3.all', op: 'has', right: 'changed' }),
      step_('n6', 'notify', 'Tell me', { title: 'Harbours', text: '{{n3.all}}' }),
    ],
    lines: [['n1', 'n2'], ['n2', 'n3'], ['n3', 'n4', 'each'], ['n3', 'n5', 'done'], ['n5', 'n6', 'yes']],
    runs: [{ id: 'r9', at: 'Today 7:00', state: 'done', long: 372 }, ...[355, 401, 362, 1120, 349, 377, 390].map((long, i) => ({ id: 'r' + (8 - i), at: `${['Yesterday', 'Tuesday', 'Monday', 'Dec 18', 'Dec 17', 'Dec 16', 'Dec 15'][i]} 7:00`, state: i === 3 ? 'bad' : 'done', now: i === 3 ? 'n2' : undefined, long }))] },
  { id: 'alarm', name: 'When the server complains', about: 'Looks into an alarm and asks what to do.', on: 'vps', auto: true, still: 'wait',
    nodes: [
      step_('n1', 'start', 'An alarm comes in', { by: 'hook', secret: 'whs_7f3a19c04be2', signed: true }, { body: 'disk of /srv at 94%', from: 'monitor.example' }),
      step_('n2', 'if', 'Is it the disk?', { left: 'n1.body', op: 'has', right: 'disk' }),
      step_('n3', 'command', 'What takes the room', { on: 'vps', p: 'harbour', shell: 'bash', script: 'du -sh /srv/* | sort -rh | head -5', stop: '5 minutes' }, { out: '41G  /srv/old\n12G  /srv/photos\n3.1G /srv/site', code: 0 }),
      step_('n4', 'agent', 'Look into it', { p: 'harbour', m: 'opus', a: 'least', lvl: 'High', say: 'The server says: {{n1.body}}. Find out why, and change nothing.', again: 'new', gives: 'text' }, { reply: 'The certificate ends in two days and its renewal failed.' }),
      step_('n5', 'ask', 'What now?', { ask: 'The server says “{{n1.body}}”. What should happen?', choices: ['Clear the old copies', 'Wait until tonight', 'Leave it to me'] }, { choice: 'Clear the old copies' }),
      step_('n6', 'message', 'Do it', { to: 'n4', say: 'Do this: {{n5.choice}}. Say what you did.', how: 'next', wait: true }, { reply: 'Cleared 38 GB of old copies. The disk stands at 51%.' }),
    ],
    lines: [['n1', 'n2'], ['n2', 'n3', 'yes'], ['n2', 'n4', 'no'], ['n3', 'n5'], ['n4', 'n5'], ['n5', 'n6']], runs: [{ id: 'r2', at: 'Tuesday 3:12', state: 'done', long: 5400 }, { id: 'r1', at: 'Dec 11, 22:40', state: 'done', long: 1260 }] },
  { id: 'issues', name: 'Answer new issues', about: 'Watches the list and drafts an answer to each.', on: 'win', auto: false, dynamic: true, still: 'skip',
    goal: { say: 'Every issue has an answer within a day.', done: ['No issue without an answer', 'Each answer names a file or a test'], lead: { m: 'fable', a: 'least', lvl: 'Max', p: 'tidepool' }, hands: ['sonnet', 'haiku'], once: 3, spend: 20, hours: 24, asks: ['Before it closes an issue'] },
    nodes: [step_('goal', 'goal', 'Goal'), step_('lead', 'lead', 'Leads'), step_('t1', 'task', 'Issue 31', { m: 'sonnet' }), step_('t2', 'task', 'Issue 33', { m: 'sonnet' }), step_('t3', 'task', 'Issue 34', { m: 'haiku' }), step_('t4', 'task', 'Issue 35', { m: 'sonnet' })], lines: [['goal', 'lead'], ['lead', 't1'], ['lead', 't2'], ['lead', 't3'], ['lead', 't4']],
    runs: [{ id: 'r1', at: '10:12', state: 'work', now: 't2', log: [{ id: 't1', took: 412, out: { reply: 'Answered: the hours are those of the harbour, not of the reader.' } }], long: 6000, cost: 6.4 }] },
];

// ---------- the history ----------
const pickFrom = (list, n) => list[((n % list.length) + list.length) % list.length];
const TITLES = { tidepool: ['Round the heights to a tenth', 'Sort the stations from north to south', 'Why the page jumps as it loads', 'Larger hours on a phone', 'Drop the photo above the table', 'Remember the last harbour', 'Test the chart at midnight', 'Tides of a leap day', 'Name the colors of the chart', 'The table is cut on a narrow page'], lantern: ['Light theme for the lantern', 'Print the week on one sheet', 'The lamp flickers at dawn', 'Dim it slowly instead of at once', 'Sound of the switch'], logbook: ['Write the entries as a table', 'Dates in two languages', 'Find words in old entries', 'Take the drafts out of the backup'], buoys: ['Read the buoys over the radio', 'Drop the old API', 'A buoy that reports twice', 'Time zones of the readings'], harbour: ['Certificates of the harbour server', 'Smaller photos for the site', 'Make the site load faster', 'Who may write to the server'], '': ['A shorter name for the app', 'What is a neap tide?', 'Compare three weather services', 'A gift for a sailor'] };
const SESSIONS = [], told_ = {}; let luck = 5;
/** Adds sessions of the app to the history, each older than the one before. */
function moreSessions(count) {
  const days = ['Today, 9:41', 'Yesterday, 18:20', 'Yesterday, 9:02', 'Tuesday, 14:35', 'Monday, 20:10', 'Monday, 9:15'], order = Object.keys(TITLES);
  for (let k = 0; k < count; k++) {
    const d = SESSIONS.length, day = days[d] || `Dec ${20 - (d - 6)}, ${9 + ((d * 5) % 11)}:${String((d * 17) % 60).padStart(2, '0')}`;
    SESSIONS.push({ id: 's' + d, day, list: Array.from({ length: [6, 7, 5, 8, 4, 6, 7, 5][d % 8] }, (_, i) => {
      const p = order[(d * 2 + ((i / 2) | 0)) % order.length], n = (told_[p] = (told_[p] || 0) + 1); luck = (luck * 31 + 7) % 997;
      const a = pickFrom(accountsAt(projectOf(p).on), luck), title = TITLES[p][(n - 1) % TITLES[p].length] + (n > TITLES[p].length ? `, part ${Math.ceil(n / TITLES[p].length)}` : '');
      return { id: `h${d}-${i}`, title, p, a: a.id, m: pickFrom(modelsOf(a.agent), luck >> 2), old: true, seed: luck, when: day.split(',')[0] };
    }) });
  }
}
moreSessions(8);
const OLDER = 2310;

// Settings: what each page holds, and what it was before.
const SETTINGS = [
  { id: 'accounts', name: 'Accounts and computers', icon: 'plug', was: 'Connections sign in agent codex claude gemini cli' },
  { id: 'agents', name: 'Agents', icon: 'bot', was: 'New chats, two instruction cards, Auto-compaction, Idle compaction, least used' },
  { id: 'look', name: 'Look and behavior', icon: 'paintbrush', was: 'Appearance theme font customize shortcuts cursor' },
  { id: 'alerts', name: 'Alerts', icon: 'bell', was: 'Notifications chime sound phone' },
  { id: 'computer', name: 'This computer', icon: 'laptop', was: 'Background, Reservations, Worktrees, tray slack discord away idle awake' },
  { id: 'data', name: 'Sync and data', icon: 'refresh-cw', was: 'Workspace sync, Workspace data, Import chats, Export, Administration' },
  { id: 'about', name: 'About', icon: 'info', was: 'App updates About changelog version' },
];
