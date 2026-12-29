// The design's sample world as a workspace of the app, so that the window over it can be set beside the page
// (native/pictures/mock/README in docs/standards/native-window.md): the same accounts, projects, chats,
// sessions and what each chat has said and is doing as the page opens.
//
//   node native/pictures/mock/world.mjs [out file]
import { writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import process from 'node:process';
import { chromium } from 'playwright';
import { servePage } from './dump.mjs';
import { answersOf, outside, catalogOf, clisOf, earlier, usageOf, versionOf } from './machine.mjs';
import { draws, made, madeOf } from './made.mjs';
import { flowsOf } from './flows.mjs';
import { extras, replyOf } from './replies.mjs';
import { kinds } from './kinds.mjs';

/** The page's clock stands at 11:58 of this day as it opens. */
const NOW = '2026-12-24T11:58:00-03:00';
const page_ = fileURLToPath(new URL('./page/', import.meta.url));

/** What the page holds, as plain data. */
const read = () => {
  // What the runs of the workflows did is worked out as they are looked at.
  for (const flow of FLOWS) for (const run of flow.runs) logOf(flow, run);
  const plain = (value) => JSON.parse(JSON.stringify(value, (key, own) => (typeof own === 'function' || key === 'beats' ? undefined : own)));
  return plain({ PLACES, PROJECTS, ACCOUNTS, MODELS, CHATS, SESSIONS, PRS, RESULTS, FLOWS, SCREEN_LIST, JOBS, FEED: S.feed, DRAFTS: S.drafts, FILES, OUTSIDE, SPACES, TEMPLATES, SKILLS, TREE, BRANCHES });
};

const id = (() => {
  const known = new Map();
  return (name) => {
    if (!known.has(name)) known.set(name, `00000000-0000-4000-8000-${String(known.size + 1).padStart(12, '0')}`);
    return known.get(name);
  };
})();

const now = Date.parse(NOW);
const iso = (at) => new Date(at).toISOString();
const DAYS = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'];
/** A time as the page writes it: `11:21`, `Yesterday 18:20`, `Mon 9:12`. */
function timeOf(text, fallback) {
  const clock = /(\d+):(\d+)/.exec(text ?? '');
  if (!clock) return fallback;
  const day = new Date(now);
  const word = text.trim().slice(0, 3).toLowerCase();
  if (word === 'yes') day.setDate(day.getDate() - 1);
  else if (DAYS.includes(word)) {
    const back = (day.getDay() - DAYS.indexOf(word) + 7) % 7 || 7;
    day.setDate(day.getDate() - back);
  }
  day.setHours(+clock[1], +clock[2], 0, 0);
  return day.getTime();
}

const PROVIDER = { Claude: 'claude', Codex: 'codex', Gemini: 'gemini' };
const LEVEL = { Default: '', Low: 'low', Medium: 'medium', High: 'high', 'Extra high': 'xhigh', Max: 'max', Persistent: 'persistent' };
const MODEL = { opus: 'opus', fable: 'fable', sonnet: 'sonnet', haiku: 'haiku', astra: 'gpt-6.3-astra', sol: 'gpt-6.2-sol', luna: 'gpt-6-luna', terra: 'gpt-6.1-terra', neon: 'gemini-4-neon', carbon: 'gemini-4-carbon', hydrogen: 'gemini-4-hydrogen' };

function workspace(world) {
  const envs = { win: 'win', wsl: 'wsl', vps: 'vps' };
  const connection = (account, place) => id(`connection ${account} ${place}`);
  const projects = new Map(world.PROJECTS.map((own) => [own.id, own]));
  const location = (project) => {
    const own = projects.get(project) ?? projects.get('');
    if (!own.path) return undefined;
    return { computerId: id(own.on === 'vps' ? 'vps pc' : 'pc'), environmentId: id(envs[own.on]), path: own.path };
  };
  const settings = (chat) => {
    const on = (projects.get(chat.p) ?? projects.get('')).on;
    const model = world.MODELS[chat.m];
    return { provider: PROVIDER[model.agent], model: MODEL[chat.m], reasoning: LEVEL[chat.lvl] ?? '', instructions: '', connectionId: connection(chat.a, on) };
  };
  // What each call printed, by its id.
  const outputs = {};
  const panel = madeOf(world, { id, iso, now, timeOf, MODEL });
  const reply = (entry, chat, at, running) => panel.reply(replyOf(entry, chat, at, running, { id, iso, now, settings, root: projects.get(chat.p)?.path ?? '', world, outputs }), entry, chat);
  /** The reply that started a chat, or wrote to it. */
  const starts = (chat) => {
    const from = world.CHATS.find((own) => own.id === chat.under);
    // The card of it stands with the reply that did: one that ended a while ago did in the first of them.
    const replies = from?.log.filter((own) => own.k === 'reply') ?? [];
    const told = replies.find((own) => own.parts.some((part) => part.with === chat.id));
    const by = told ?? (chat.run ? replies.at(-1) : (replies.find((own) => own.end) ?? replies.at(-1)));
    return by ? { startedBy: { chatId: id(from.id), runId: id(`run ${by.id}`) } } : {};
  };
  const conversations = [];
  const place = new Map();
  // Each account's replies of the last weeks stand in an old chat of its own.
  const spent = new Set();
  const before = (own) => {
    if (spent.has(own.a)) return [];
    spent.add(own.a);
    const account = world.ACCOUNTS[own.a];
    const models = { Claude: ['fable', 'opus', 'opus', 'sonnet'], Codex: ['astra', 'sol'], Gemini: ['neon'] }[account.agent];
    return earlier(account, models, (m) => settings({ ...own, m, lvl: 'High' }), now, id);
  };
  for (const chat of world.CHATS) {
    const messages = [];
    let last = now - 3600e3;
    chat.log.forEach((entry, index) => {
      const at = chat.run && index >= chat.log.length - 2 ? now - Math.max(1, Math.round(chat.since)) * 1000 : timeOf(entry.at, now - 3600e3);
      if (entry.k === 'mail') messages.push({ id: id(entry.id), role: 'user', blocks: [{ type: 'markdown', text: entry.text }], status: 'complete', createdAt: iso(at), fromChat: { chatId: id(entry.with), name: world.CHATS.find((own) => own.id === entry.with)?.title ?? '' } });
      if (entry.k === 'me' || entry.k === 'mine') messages.push({ id: id(entry.id ?? `${chat.id} ${index}`), role: 'user', blocks: [{ type: 'markdown', text: entry.text }], status: 'complete', createdAt: iso(at) });
      if (entry.k === 'reply') messages.push(reply(entry, chat, at, !entry.end && !!chat.run));
      last = at;
    });
    // How full its context is, as its last reply told.
    const told = messages.findLast((own) => own.role === 'assistant');
    if (told && chat.ctx) told.usage = { ...told.usage, contextInput: chat.ctx * 1000, contextWindow: 400000, compactWindow: 400000, cache: { at: iso(chat.run ? now : Math.min(last + (told.durationMs ?? 0), now)), ttl: 3600 } };
    conversations.push({
      id: id(chat.id), title: chat.title, titleStatus: 'generated', settings: settings(chat), location: location(chat.p), createdAt: iso(last - 60e3), updatedAt: iso(last), messages,
      ...(chat.in === 'history' ? { archived: true } : {}), ...starts(chat),
      ...(chat.worktree ? { worktree: { id: id(`tree ${chat.id}`), folder: projects.get(chat.p)?.path ?? '', branch: chat.branch } } : {}),
    });
    place.set(chat.id, conversations.length - 1);
  }
  const sessions = [{ id: id('session now'), environmentId: id('win'), startedAt: iso(now - 4 * 3600e3) }];
  for (const session of world.SESSIONS) {
    const began = timeOf(session.day, now - 86400e3 * (sessions.length + 1));
    sessions.push({ id: id(session.id), environmentId: id('win'), startedAt: iso(began) });
    session.list.forEach((old, index) => {
      if (place.has(old.id)) return;
      const at = began + (index + 1) * 600e3;
      const chat = { ...old, lvl: 'High' };
      conversations.push({
        id: id(old.id), title: old.title, titleStatus: 'generated', settings: settings(chat), location: location(old.p), createdAt: iso(at), updatedAt: iso(at), archived: true,
        messages: [
          ...before(old),
          { id: id(`${old.id} asked`), role: 'user', blocks: [{ type: 'markdown', text: old.title }], status: 'complete', createdAt: iso(at - 60e3) },
          { id: id(`${old.id} said`), role: 'assistant', blocks: [{ type: 'markdown', text: old.said ?? 'Done.' }], status: 'complete', createdAt: iso(at), runId: id(`run ${old.id}`), settings: settings(chat), modelName: world.MODELS[old.m].name, durationMs: 48000 },
        ],
      });
    });
  }
  const flows = flowsOf(world, {
    id, iso, now, timeOf, location, settings, environment: (on) => id(envs[on]),
    provider: (own) => PROVIDER[world.MODELS[own].agent], model: (own) => MODEL[own], level: (own) => LEVEL[own] ?? '',
  });
  conversations.push(...flows.conversations);
  // The screens: each with a small page of its own, those of a group in it, and their jobs.
  const minutes = (count) => iso(now - count * 60e3);
  const groups = [...new Set(world.SCREEN_LIST.map((own) => own.group))].filter(Boolean);
  const environment = (own) => id(envs[own.on]);
  const screens = () => ({
    list: world.SCREEN_LIST.map((own, index) => {
      const project = projects.get(world.CHATS.find((chat) => chat.id === own.chat)?.p)?.path ?? '';
      return {
        id: id(`screen ${own.id}`), revision: 1, title: own.name, description: '', icon: own.icon, environmentId: environment(own), project, folder: project,
        conversationId: id(own.chat || 'no chat'), createdAt: minutes(300 + index), updatedAt: minutes(10 + index), commands: 0, tools: 0, allowed: true, running: 0,
        ...(own.group ? { group: id(`group ${own.group}`) } : {}), html: `<h1>${own.name}</h1>`,
      };
    }),
    groups: groups.map((name) => ({ id: id(`group ${name}`), name, environmentId: environment(world.SCREEN_LIST.find((own) => own.group === name)), createdAt: minutes(400) })),
    jobs: Object.fromEntries(world.SCREEN_LIST.map((own) => [id(`screen ${own.id}`), world.JOBS.filter((job) => job.screen === own.id).map((job) => ({
      job: { id: id(`job ${job.id}`), label: job.name, params: {}, keep: true, state: 'done', exitCode: 0, startedAt: iso(timeOf(job.at, now)), durationMs: job.secs * 1000 },
      text: job.out.map((line) => `${line}\n`).join(''),
    }))])),
  });
  const accounts = Object.values(world.ACCOUNTS);
  const connections = accounts.flatMap((own) => own.on.map((on) => ({ id: connection(own.id, on), environmentId: id(envs[on]), accountId: id(own.id), profile: own.name.includes('CLI login') ? 'existing' : 'isolated' })));
  const statuses = Object.fromEntries(connections.map((own) => {
    const account = accounts.find((one) => id(one.id) === own.accountId);
    return [own.id, { id: PROVIDER[account.agent], installed: true, version: versionOf(PROVIDER[account.agent]), auth: 'ready', detail: 'Signed in', location: 'Windows', account: account.name }];
  }));
  const separated = (path, on) => (on === 'win' ? path.replaceAll('/', '\\') : path || '/');
  const told = {
    // The folders of each computer, by its environment and their paths.
    folders: Object.fromEntries(Object.entries(world.TREE).map(([on, tree]) => [id(envs[on]), Object.fromEntries(Object.entries(tree).map(([path, names]) => [separated(path, on), {
      path: separated(path, on),
      parent: path.includes('/') ? separated(path.slice(0, path.lastIndexOf('/')), on) : null,
      entries: names.map((name) => ({ name: name.replace('*', ''), path: separated(`${path}/${name.replace('*', '')}`, on), hidden: name[0] === '.', repository: name.endsWith('*') })),
      places: on === 'win' ? [{ kind: 'home', name: 'Home', path: 'C:\\Users\\me' }, { kind: 'drive', name: 'C:', path: 'C:' }, { kind: 'drive', name: 'D:', path: 'D:' }] : [{ kind: 'home', name: 'Home', path: '/home/me' }, { kind: 'root', name: '/', path: '/' }],
    }]))])),
    repositories: Object.fromEntries(world.PROJECTS.filter((own) => own.path).map((own) => [own.path, { repository: true, current: world.CHATS.find((chat) => chat.p === own.id && chat.in === 'chats' && chat.branch && chat.branch !== 'main')?.branch ?? 'main', commit: '4f1c2aa', default: 'main', branches: (world.BRANCHES[own.id] ?? ['main']).map((name) => ({ name: name.replace('origin/', ''), ...(name.startsWith('origin/') ? { remote: 'origin' } : {}) })) }])),
    commands: world.SKILLS.filter(([, , , on]) => on).map(([name, , description]) => ({ name, description })),
    mentions: Object.values(world.FILES).flat().map((path) => ({ kind: 'file', name: path, path, token: `@${path}` })),
  };
  return {
    version: 3,
    now: iso(now),
    installation: { id: id('win'), computerId: id('pc'), name: 'Desktop', platform: 'windows' },
    fleet: {
      computers: [{ id: id('pc'), name: 'Desktop' }, { id: id('vps pc'), name: 'VPS' }],
      environments: [
        { id: id('win'), computerId: id('pc'), name: 'Windows', platform: 'windows' },
        { id: id('wsl'), computerId: id('pc'), name: 'WSL · Ubuntu', platform: 'wsl', distribution: 'Ubuntu', discoveredOn: id('win') },
        { id: id('vps'), computerId: id('vps pc'), name: 'Linux', platform: 'linux' },
      ],
      accounts: accounts.map((own) => ({ id: id(own.id), name: own.name, provider: PROVIDER[own.agent], purpose: 'personal' })),
      connections,
    },
    accountColors: accounts.map((own) => ({ accountId: id(own.id), color: own.hue })),
    // Chosen as the first chat of each began, by which the projects stand as the page has them.
    folderIcons: world.PROJECTS.filter((own) => own.path).map((own, index) => ({ environmentId: id(envs[own.on]), path: own.path, icon: own.icon, chosenAt: iso(now - (30 - index) * 86400e3) })),
    pins: world.CHATS.filter((own) => own.pin).map((own) => ({ conversationId: id(own.id), at: iso(now - 86400e3) })),
    appSessions: sessions,
    preferences: { lastProvider: 'claude', modelByProvider: { claude: 'opus', codex: 'gpt-6.3-astra', gemini: 'gemini-4-neon' }, reasoningByProvider: { claude: { opus: 'max', fable: 'max', sonnet: 'high', haiku: 'high' }, codex: { 'gpt-6.3-astra': 'high' } }, balanceAccounts: true, idleCompactTokens: 200000, recentLocations: world.PROJECTS.filter((own) => own.path).map((own) => location(own.id)) },
    autoCompactDefaults: { claude: 400000 },
    conversations,
    inputTemplates: world.TEMPLATES.map((own) => ({ id: id(own.id), name: own.name, body: own.text })),
    told,
    accounts: { clis: ['claude', 'codex', 'gemini'].map((own) => ({ id: own, installed: true, version: versionOf(own), auth: 'ready', detail: 'Signed in', location: 'Windows' })), statuses, models: Object.fromEntries(connections.map((own) => [own.id, catalogOf(world, accounts.find((one) => id(one.id) === own.accountId).agent, MODEL, LEVEL)])), usage: usageOf(accounts.map((own) => ({ ...own, key: id(own.id) })), connections, now), presence: [{ environmentId: id('vps'), online: true, connections: connections.filter((own) => own.environmentId === id('vps')).map((own) => ({ connectionId: own.id, ...statuses[own.id] })), features: ['signIn', 'usage'], queues: true, repositories: true }], ...clisOf(id) },
    answers: { load_drafts: { version: 1, drafts: world.DRAFTS.map((own) => ({ key: `scratch:${id(own.id)}`, text: own.text, updatedAt: now - 7200e3, scratch: { computerId: location(own.p)?.computerId ?? id('pc'), location: location(own.p), settings: settings(own), createdAt: now - 7200e3 } })) }, installed_fonts: [{ family: 'Consolas', mono: true }], read_tool_output: { $by: 'toolId', ...outputs }, ...answersOf(world, now, id), ...outside(world, now, id, { connection, location, on: (own) => (projects.get(own.p) ?? projects.get('')).on }), ...panel.answers(conversations), ...flows.answers },
    // The chats that ended while their reader looked elsewhere.
    unread: world.CHATS.filter((own) => own.in === 'chats' && (own.state === 'done' || own.log.at(-1)?.parts?.some((part) => part.k === 'fail' && !part.done))).map((own) => id(own.id)),
    feed: world.FEED.map((own) => ({ at: iso(now + own.at * 1000), icon: own.icon, chat: id(own.c), says: own.text })),
    screens: screens(),
    names: { ...Object.fromEntries(world.CHATS.map((own) => [own.id, id(own.id)])), flows: { ...flows.ids, ...flows.runs } },
  };
}

const out = process.argv[2] ?? fileURLToPath(new URL('../workspaces/world.json', import.meta.url));
const served = await servePage(page_);
const browser = await chromium.launch({ channel: 'msedge' });
try {
  const page = await browser.newPage();
  await page.goto(`${served.address}test.html`);
  await page.waitForFunction("typeof drawn !== 'undefined' && typeof startOver !== 'undefined' && document.querySelector('.as')");
  const all = `({ ...(${read})(), EXTRAS: (${extras})(), ...JSON.parse(JSON.stringify((${made})())) })`;
  const world = await page.evaluate(`(() => { S.pace = 0; startOver(true); return ${all}; })()`);
  world.DRAWN = await page.evaluate(`(${draws})()`);
  const own = workspace(world);
  // The chats of each kind stand beside the others, for the places that ask for them, with what they sent.
  const more = { ...(await page.evaluate(`(() => { (${kinds})(); return ${all}; })()`)), DRAWN: world.DRAWN };
  const beside = workspace(more), known = new Set(own.conversations.map((one) => one.id));
  own.kinds = beside.conversations.filter((one) => !known.has(one.id));
  own.names.kinds = Object.fromEntries(more.CHATS.filter((one) => !known.has(id(one.id))).map((one) => [one.id, id(one.id)]));
  for (const name of ['read_tool_output_image', 'read_tool_output_file', 'read_tool_output_table', 'read_tool_output_document']) own.answers[name] = beside.answers[name];
  await writeFile(out, `${JSON.stringify(own, null, 1)}\n`);
  console.log(`${world.CHATS.length} chats, ${world.SESSIONS.length} sessions in ${out}`);
} finally {
  await browser.close();
  served.close();
}
