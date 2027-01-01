// What the sample world says of its accounts and of the computer it runs on: how much of each limit was used, what
// the replies of the last weeks cost and how long they took, who uses the computer, and what it was reserved for.
// The page draws most of this from numbers of its own (page/pages.js), so the same accounts lead here as there.

const HOUR = 3600e3;
const DAY = 24 * HOUR;
const GB = 2 ** 30;
const MODELS = { fable: 'claude-fable-5-2', opus: 'claude-opus-5-5', sonnet: 'claude-sonnet-5-5', haiku: 'claude-haiku-4-5', astra: 'gpt-6.3-astra', sol: 'gpt-6.2-sol', luna: 'gpt-6-luna', terra: 'gpt-6.1-terra', neon: 'gemini-4-neon', carbon: 'gemini-4-carbon', hydrogen: 'gemini-4-hydrogen' };
/** What each account's replies cost in a week, about as the page has it. */
const WEEK = { a3: 60.2, a1: 49.1, a2: 42.3, c1: 39.4, a7: 24.3, a13: 16, a5: 15.9, c2: 13.9, a4: 12.4, a6: 6.4, a8: 5.2, c4: 2.1, c5: 1.4, g1: 0.9 };
const VERSIONS = { claude: '2.1.340', codex: '0.178.0', gemini: '1.5.28' };

/** A share between 0 and 1 that is the same for the same number. */
const jig = (n) => {
  const x = Math.sin(n * 127.1 + 11.7) * 43758.5453;
  return x - Math.floor(x);
};
const iso = (at) => new Date(at).toISOString();

/** When a limit starts again, from what the page writes of it: `Sat 09:00`, `Jan 9`. */
function resetOf(text, now) {
  const clock = /(\d+):(\d+)/.exec(text);
  if (!clock) return Date.parse(`${text} ${text.startsWith('Jan') ? 2027 : 2026} 09:00 GMT-0300`);
  const at = new Date(now);
  const day = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'].indexOf(text.slice(0, 3).toLowerCase());
  at.setDate(at.getDate() + ((day - at.getDay() + 7) % 7));
  at.setHours(+clock[1], +clock[2], 0, 0);
  return at.getTime() > now ? at.getTime() : at.getTime() + 7 * DAY;
}

/** The limits of an account of the page, as its CLI reports them. */
function limitsOf(own, now, id) {
  const reset = own.reset ? resetOf(own.reset, now) : now + 3 * DAY;
  const provider = { Claude: 'claude', Codex: 'codex', Gemini: 'gemini' }[own.agent];
  const limit = (name, label, used, minutes, at, more) => ({ id: name, label, usedPercent: used, resetsAt: at / 1000, windowMinutes: minutes, bucket: provider, ...more });
  const windows = [];
  if (own.used.h5 !== undefined) windows.push(limit('five_hour', '5-hour', own.used.h5, 300, Date.parse(`2026-12-24T${own.used.h5 < 100 ? '14:30' : '15:10'}:00-03:00`)));
  if (own.used.week !== undefined) windows.push(limit('seven_day', 'Weekly', own.used.week, 10_080, reset));
  if (own.used.fable !== undefined) windows.push(limit('fable-weekly', 'Fable weekly', own.used.fable, 10_080, reset, { model: 'fable' }));
  if (own.used.month !== undefined) windows.push(limit('thirty_day', '30-day', own.used.month, 43_200, reset));
  return { provider, checkedAt: Math.round(now / 1000) - 60, windows, context: null, detail: '', connectionId: id };
}

/** Every account's limits, by its connections. */
export const usageOf = (accounts, connections, now) => Object.fromEntries(connections.flatMap((own) => {
  const account = accounts.find((one) => one.key === own.accountId);
  return Object.keys(account.used).length ? [[own.id, limitsOf(account, now, own.id)]] : [];
}));

/**
 * The replies the accounts had in the last two weeks, for chats of theirs to begin with: what each cost, how long it
 * took, and what the account's limits said before and after.
 */
export function earlier(account, models, settings, now, id) {
  const weekly = WEEK[account.id];
  if (!weekly) return [];
  const seed = [...account.id].reduce((sum, letter) => sum * 31 + letter.charCodeAt(0), 7) % 9973;
  const made = [];
  for (let back = 13; back >= 0; back--) {
    const today = new Date(now - back * DAY);
    today.setHours(0, 0, 0, 0);
    for (let turn = 0; turn < 3; turn++) {
      const luck = jig(seed + back * 7 + turn * 131);
      const hour = 8.5 + ((turn + luck) / 3) * (back ? 14.5 : 3);
      const usd = (weekly / 21) * (0.45 + 1.1 * jig(seed * 3 + back * 13 + turn)) * (back > 6 ? 0.85 : 1);
      made.push({ at: today.getTime() + hour * HOUR, usd, model: models[Math.floor(jig(seed + back + turn * 17) * models.length)], luck });
    }
  }
  const reset = account.reset ? resetOf(account.reset, now) : now + 3 * DAY;
  const span = (account.used.month === undefined ? 7 : 30) * DAY;
  const began = (at) => reset - Math.ceil((reset - at) / span) * span;
  // What was used of each limit so far: this window's costs come to what the account's limit stands at.
  const current = made.filter((own) => own.at >= began(now));
  const all = current.reduce((sum, own) => sum + own.usd, 0) || 1;
  const fable = current.filter((own) => own.model === 'fable').reduce((sum, own) => sum + own.usd, 0) || 1;
  const read = (at, spent) => {
    const of = (list) => list.filter((own) => own.at < at && began(own.at) === began(at)).reduce((sum, own) => sum + own.usd, 0);
    const long = (account.used.week ?? account.used.month ?? 0) / all;
    const windows = [{ id: 'seven_day', label: account.used.month === undefined ? 'Weekly' : '30-day', usedPercent: Math.min(100, Math.round((of(made) + spent.all) * long)), resetsAt: iso(began(at) + span) }];
    if (account.used.fable) windows.push({ id: 'fable-weekly', label: 'Fable weekly', usedPercent: Math.min(100, Math.round(((of(made.filter((own) => own.model === 'fable')) + spent.fable) * account.used.fable) / fable)), resetsAt: iso(began(at) + span) });
    return { checkedAt: Math.round(at / 1000), windows, balance: null, extraUsed: null, currency: null };
  };
  return made.flatMap((own, index) => {
    const name = `spent ${account.id} ${index}`;
    const ms = Math.round((4 + 26 * own.luck) * 60e3);
    const run = id(`run ${name}`);
    const spent = { thinking: Math.round(ms * 0.42), commands: Math.round(ms * 0.29), user: Math.round(ms * 0.09), held: Math.round(ms * 0.05) };
    spent.startup = ms - spent.thinking - spent.commands - spent.user - spent.held;
    return [
      { id: id(`${name} asked`), role: 'user', blocks: [{ type: 'markdown', text: 'Go on.' }], status: 'complete', createdAt: iso(own.at - 5000) },
      {
        id: id(`${name} said`), role: 'assistant', blocks: [{ type: 'markdown', text: 'Done.' }], status: 'complete', createdAt: iso(own.at), durationMs: ms, runId: run, settings: settings(own.model),
        usage: { revision: 1, scope: 'reply', model: MODELS[own.model], input: Math.round(own.usd * 200_000), cachedInput: Math.round(own.usd * 150_000), output: Math.round(own.usd * 9000), costUsd: +own.usd.toFixed(2), costFrom: 0 },
        accountUsage: { version: 1, revision: 2, runId: run, before: read(own.at, { all: 0, fable: 0 }), after: read(own.at + ms, { all: own.usd, fable: own.model === 'fable' ? own.usd : 0 }) },
        timeSpent: { version: 1, revision: 1, runId: run, spent, timeline: { kinds: Object.keys(spent), runs: Object.values(spent).flatMap((took, kind) => [kind, took]) } },
      },
    ];
  });
}

/** What the computer's processor, memory and graphics do, and who uses them. */
function resources(world, now, id) {
  const point = (at) => {
    const t = at / 1000;
    const wave = (base, one, two, i) => base + Math.sin(t / 47 + i) * one + Math.sin(t / 15.3 + i) * two;
    return { at, cpu: wave(38, 9, 6, 0), memory: wave(0.6, 0.015, 0.004, 1) * 64 * GB, gpu: wave(9, 4, 2, 2) };
  };
  const history = Array.from({ length: 300 }, (_, index) => point(now - (299 - index) * 2000));
  const last = history.at(-1);
  const at = world.CHATS.filter((own) => own.in === 'chats' && own.run && !own.hidden).slice(0, 5);
  const program = (name, processes, cpu, memory, gpu = 0) => ({ name, processes, cpu, memory: memory * GB, gpu, gpuMemory: gpu ? gpu * 0.2 * GB : 0 });
  const owner = (who, studio, programs) => {
    const sum = (key) => programs.reduce((all, own) => all + own[key], 0);
    return { owner: who, studio, processes: sum('processes'), cpu: sum('cpu'), memory: sum('memory'), gpu: sum('gpu'), gpuMemory: sum('gpuMemory'), ended: 0, programs };
  };
  const owners = [
    owner('app', true, [program('agent-studio.exe', 3, 14, 1.9, 4), program('claude.exe', 5, 8, 1.2)]),
    ...at.map((own, i) => owner({ chat: id(own.id) }, true, [program(i % 2 ? 'cargo.exe' : 'node.exe', 2 + i, 3 + ((i * 7) % 11), 0.9 + (i % 3) * 0.7)])),
    owner('user', false, [program('msedge.exe', 24, 4.5, 6.1, 2), program('Code.exe', 11, 3, 4.4, 1), program('Spotify.exe', 6, 1.5, 3.7)]),
    owner('wsl', false, [program('vmmemWSL', 1, 5, 8.6)]),
    owner('system', false, [program('System', 180, 4, 6.4, 1)]),
  ];
  return {
    at: now, cpu: { total: last.cpu, studio: 28 }, memory: { total: 64 * GB, used: last.memory, studio: 9.4 * GB }, gpu: { total: last.gpu, studio: 4 },
    history: history.map((own) => [own.at, own.cpu, own.cpu * 0.7, own.memory, 9.4 * GB, own.gpu, own.gpu * 0.4]),
    details: { owners, adapters: [{ name: 'NVIDIA GeForce RTX 4080', utilization: last.gpu, studio: 4, engines: [{ kind: '3D', utilization: last.gpu }, { kind: 'VideoDecode', utilization: 3 }], memoryUsed: 5.2 * GB, memoryTotal: 16 * GB, studioMemory: 0.8 * GB }] },
  };
}

/** The builds and tests under way, those that wait, and what was measured before. */
function reservations(world, now, id) {
  const busy = world.CHATS.filter((own) => own.run?.b);
  const works = busy.filter((own) => ['build', 'test', 'run'].includes(own.run.b.b)).map((own) => ({ conversationId: id(own.id), weight: own.run.b.b === 'build' ? 'build' : 'run', ...(own.run.b.b === 'test' ? { run: 'tests' } : {}), label: `\`${own.run.b.what}\``, since: now - Math.max(3, Math.round(own.run.t ?? 0)) * 1000 }));
  const slots = busy.filter((own) => own.run.b.b === 'hold').map((own) => ({ conversationId: id(own.id), label: `\`${own.run.b.what ?? 'Build'}\``, weight: 'build', since: now - 34_000 }));
  return { revision: 1, works, slots };
}

const measured = (id, now) => [
  ['Import of a month', 'readings', Date.parse('2026-12-21T16:20:00-03:00'), 125_000, 41_000, true],
  ['Frame times of the chart', 'tide', Date.parse('2026-12-23T10:53:00-03:00'), 217_000, 41_000, false],
].map(([purpose, chat, askedAt, windowMs, waitedMs, beside], index) => ({
  id: `pc-${index + 1}`, conversationId: id(chat), purpose, minutes: 5, askedAt, openedAt: askedAt + waitedMs, endedAt: askedAt + waitedMs + windowMs, endedBy: 'release', waitedMs, windowMs, contaminated: beside,
  ranBeside: beside ? [{ conversationId: id('radio'), label: '`cargo build --release`', ms: 22_000 }] : [],
  blockers: [{ conversationId: id('export'), label: '`npm run build`', ms: waitedMs }], others: [],
  held: { chats: 2, ms: 72_000, refused: 3, causes: [{ conversationId: id('export'), label: '`npm run build`', ms: 72_000 }] },
  machine: { samples: 60, cpuAverage: 34, cpuPeak: 71, holderAverage: 26, othersAverage: 8, othersPeak: 22, memoryTotal: 64 * GB, memoryUsedPeak: 41 * GB, memoryAvailableLeast: 23 * GB, programs: [{ name: 'node.exe', owner: { chat: id(chat) }, processes: 4, cpuAverage: 26, cpuPeak: 58, memoryPeak: 1.9 * GB }] },
}));

/** What the app answers to the calls the pages of this computer make. */
export const answersOf = (world, now, id) => ({
  resource_usage: resources(world, now, id),
  pc_state: reservations(world, now, id),
  pc_history: measured(id, now),
  background_work: world.CHATS.filter((own) => own.watch).map((own) => ({ kind: 'snapshot', conversationId: id(own.id), monitored: true, runs: own.back.map((run) => ({ id: run.id, runId: id(`run ${own.log.at(-1).id}`), kind: 'monitor', label: own.watch, elapsedMs: run.t * 1000 })) })),
  pc_settings: { lullMinutes: 3, heavy: null, freeGb: null, suits: { heavy: 8, freeGb: 8 } },
  worktree_folder: { chosen: 'C:\\Projects', path: 'C:\\Projects\\worktrees' },
  // Its chats have none, but at the places of trees.mjs.
  manage_worktrees: { keepFree: 50, days: 3, agreed: false, hasRead: true, cleans: false, projects: [] },
  desktop_notification_settings: { enabled: true, sound: true },
  window_behavior: { closeToTray: true, starts: false },
  app_update_status: { phase: 'current', channel: 'beta', checkedAt: now - 240_000 },
  cli_update_status: { automatic: { claude: true, codex: true, gemini: true }, statuses: Object.keys(VERSIONS).flatMap((provider) => ['win', 'wsl', 'vps'].map((place) => ({ provider, environmentId: id(place), phase: 'current', version: VERSIONS[provider], checkedAt: now - 600_000 }))) },
  relay_resume: 'https://sync.example',
  relay_disconnect: null,
  work_for_devices: [],
  relay_sync: { left: 0, notice: '' },
});

/** The distribution there is, and the CLIs in each place of this computer. */
export const clisOf = (id) => {
  const there = (folder) => Object.fromEntries(Object.keys(VERSIONS).map((own) => [own, { id: own, installed: true, version: VERSIONS[own], auth: 'ready', detail: 'Signed in', location: folder, path: `${folder}/${own}` }]));
  return {
    wsl: { distributions: [{ id: id('wsl'), name: 'Ubuntu', running: true }], warning: null },
    inventories: Object.fromEntries([['win', 'C:/CLIs'], ['wsl', '/usr/bin']].map(([place, folder]) => [id(place), Object.values(there(folder))])),
  };
};

/** The models an account of `agent` offers. */
export const catalogOf = (world, agent, MODEL, LEVEL) => Object.entries(world.MODELS).filter(([, own]) => own.agent === agent).map(([key, own]) => ({ id: MODEL[key], name: own.name, reasoningLevels: own.levels.map((level) => LEVEL[level]).filter((level) => level && level !== 'persistent'), defaultReasoning: '', contextWindow: 400000, fastMode: !!own.fast, persistent: own.levels.includes('Persistent') }));

/** The version of an agent's CLI. */
export const versionOf = (provider) => VERSIONS[provider];

/** The chats the CLIs have of their own, and the workspaces of the relay. */
export const outside = (world, now, id, { connection, location, on }) => ({
  list_import_sources: [{ id: 'cli', provider: 'claude', environmentId: id('win'), connectionId: connection('a1', 'win') }],
  list_importable_chats: {
    source: 'cli',
    // Those of Claude Code, whose places this one is of.
    chats: world.OUTSIDE.filter((own) => own.a.startsWith('a')).map((own, index) => ({
      key: own.id, session: own.id, title: own.title, preview: own.title, path: location(own.p)?.path ?? '', origin: 'cli', model: MODELS[own.m], createdAt: iso(now - 200 * HOUR),
      updatedAt: iso(now - [1, 2, 24, 26, 70, 72, 122][index] * HOUR), connectionId: connection(own.a, on(own)), location: location(own.p) ?? { computerId: id('pc'), environmentId: id('win'), path: '' },
    })),
  },
  // Its phone and a laptop's browser, and the workspaces, by what it is asked for.
  relay_request: { $by: 'path', 'v1/devices': { status: 200, body: { alerts: true, devices: [
    { id: 'phone', kind: 'phone', name: 'iPhone', seen: now - 2 * 60_000, alerts: true },
    { id: 'laptop', kind: 'computer', name: 'Browser on macOS', seen: now - 26 * HOUR, alerts: false },
  ] } }, 'v1/workspace-admin': { status: 200, body: { role: 'admin', workspaceId: 'space 0', workspaces: world.SPACES.map((own, index) => ({ id: `space ${index}`, name: own.name, role: own.role === 'Administrator' ? 'admin' : 'member', enabled: own.on })) } } },
});
