// The design's sample world as a workspace of the app, so that the window over it can be set beside the page
// (native/pictures/mock/README in docs/REVAMP.md): the same accounts, projects, chats, sessions and what each chat
// has said and is doing as the page opens.
//
//   node native/pictures/mock/world.mjs [out file]
import { writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import process from 'node:process';
import { chromium } from 'playwright';
import { servePage } from './dump.mjs';
import { flowsOf } from './flows.mjs';

/** The page's clock stands at 11:58 of this day as it opens. */
const NOW = '2026-12-24T11:58:00-03:00';
const page_ = fileURLToPath(new URL('./page/', import.meta.url));

/** What the page holds, as plain data. */
const read = () => {
  // What the runs of the workflows did is worked out as they are looked at.
  for (const flow of FLOWS) for (const run of flow.runs) logOf(flow, run);
  const plain = (value) => JSON.parse(JSON.stringify(value, (key, own) => (typeof own === 'function' || key === 'beats' ? undefined : own)));
  return plain({ PLACES, PROJECTS, ACCOUNTS, MODELS, CHATS, SESSIONS, PRS, RESULTS, FLOWS, SCREEN_LIST, JOBS, FEED: S.feed, DRAFTS: S.drafts, FILES });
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
  const tool = (call, chat) => {
    const base = { revision: 1, category: 'tool', status: call.state === 'run' ? 'running' : call.state === 'bad' ? 'error' : 'complete', facts: [], sources: [], agents: [], id: call.id, startMs: Math.round((call.from ?? 0) * 1000), elapsedMs: Math.round((call.took ?? 1) * 1000) };
    const root = projects.get(chat.p)?.path ?? '';
    const slash = root.includes('\\') ? '\\' : '/';
    const path = (own) => (root ? `${root}${slash}${own.replaceAll('/', slash)}` : own);
    const command = (own) => ({ name: 'Bash', operation: 'command', commandRun: true, shell: 'bash', command: own, detail: call.why, output: { lines: call.out?.length ?? 1, bytes: 200, exitCode: call.state === 'bad' ? 1 : 0 } });
    const made = {
      read: () => ({ name: 'Read', operation: 'read', path: path(call.what) }),
      find: () => ({ name: 'Grep', operation: 'grep', query: call.what, path: root }),
      edit: () => ({ name: call.fresh ? 'Write' : 'Edit', operation: call.fresh ? 'write' : 'edit', path: path(call.what) }),
      run: () => command(call.what),
      test: () => command(call.what),
      build: () => command(call.what),
      web: () => ({ category: 'search', name: 'Web search', query: call.what, sources: (call.pages ?? []).map(([title, url]) => ({ title, url: `https://${url}` })) }),
      agents: () => ({ category: 'agent', name: 'Agents', agents: chat.helpers.map((own) => ({ id: own.id, name: own.name, status: own.t < own.secs ? 'running' : 'complete', task: own.asked, startMs: base.startMs, model: own.m, messages: [] })) }),
    }[call.t];
    if (!made) return null;
    const own = { ...base, ...made() };
    return { type: 'activity', text: own.name, tool: own };
  };
  const reply = (entry, chat, at, running) => {
    const blocks = [];
    for (const part of entry.parts) {
      if (part.k === 'say') blocks.push({ type: 'markdown', text: part.full ?? part.text });
      if (part.k === 'work')
        for (const call of part.calls) {
          if (call.t === 'think') blocks.push({ type: 'reasoning', id: call.id, revision: 1, text: call.text ?? '' });
          else {
            const block = tool(call, chat);
            if (block) blocks.push(block);
          }
        }
    }
    const asks = entry.parts.filter((part) => part.k === 'ask' && !part.done);
    const questions = asks.map((part) => ({
      id: part.id,
      status: 'pending',
      questions: part.list.map((q) => ({ id: q.ask, header: q.ask.slice(0, 12), question: q.ask, multiSelect: !!q.several, options: q.options.map(([label, description]) => ({ label, description: description ?? '' })) })),
    }));
    // What stopped it: a failure, or a limit of its account that resets later.
    const failed = entry.parts.find((part) => part.k === 'fail' && !part.done);
    const limited = entry.parts.find((part) => part.k === 'limit' && !part.done);
    const stopped = failed || limited;
    return {
      id: id(entry.id), role: 'assistant', blocks, status: stopped ? 'error' : running ? 'running' : 'complete', createdAt: iso(at), runId: id(`run ${entry.id}`),
      settings: settings({ ...chat, m: entry.m ?? chat.m, a: entry.a ?? chat.a }), modelName: world.MODELS[entry.m ?? chat.m].name, executionLabel: 'Desktop / Windows',
      ...(running && !stopped ? {} : { durationMs: Math.round((entry.end?.took ?? 48) * 1000) }), ...(questions.length ? { questions } : {}),
      ...(failed ? { error: failed.text } : {}), ...(limited ? { usageLimit: { text: "You've hit your weekly limit" }, autoContinue: { at: iso(now + 3.4 * 3600e3), changedAt: iso(at) } } : {}),
      ...(chat.steps && running ? { plan: { steps: chat.steps.map(([text, state]) => ({ text, status: state === 'done' ? 'complete' : state === 'now' ? 'running' : 'pending' })) } } : {}),
    };
  };
  const conversations = [];
  const place = new Map();
  for (const chat of world.CHATS) {
    const messages = [];
    let last = now - 3600e3;
    chat.log.forEach((entry, index) => {
      const at = chat.run && index >= chat.log.length - 2 ? now - Math.max(1, Math.round(chat.since)) * 1000 : timeOf(entry.at, now - 3600e3);
      if (entry.k === 'mine') messages.push({ id: id(entry.id ?? `${chat.id} ${index}`), role: 'user', blocks: [{ type: 'markdown', text: entry.text }], status: 'complete', createdAt: iso(at) });
      if (entry.k === 'reply') messages.push(reply(entry, chat, at, !entry.end && !!chat.run));
      last = at;
    });
    conversations.push({
      id: id(chat.id), title: chat.title, titleStatus: 'generated', settings: settings(chat), location: location(chat.p), createdAt: iso(last - 60e3), updatedAt: iso(last), messages,
      ...(chat.in === 'history' ? { archived: true } : {}), ...(chat.under ? { startedBy: { conversationId: id(chat.under) } } : {}),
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
    return [own.id, { id: PROVIDER[account.agent], installed: true, version: '1.2.3', auth: 'ready', detail: 'Signed in', location: 'Windows', account: account.name }];
  }));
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
    folderIcons: world.PROJECTS.filter((own) => own.path).map((own) => ({ environmentId: id(envs[own.on]), path: own.path, icon: own.icon, chosenAt: iso(now - 86400e3) })),
    pins: world.CHATS.filter((own) => own.pin).map((own) => ({ conversationId: id(own.id), at: iso(now - 86400e3) })),
    appSessions: sessions,
    preferences: { lastProvider: 'claude', modelByProvider: { claude: 'opus', codex: 'gpt-6.3-astra', gemini: 'gemini-4-neon' }, reasoningByProvider: { claude: 'max' }, recentLocations: world.PROJECTS.filter((own) => own.path).map((own) => location(own.id)) },
    conversations,
    screens: screens(),
    accounts: { clis: ['claude', 'codex', 'gemini'].map((own) => ({ id: own, installed: true, version: '1.2.3', auth: 'ready', detail: 'Signed in', location: 'Windows' })), statuses, presence: [{ environmentId: id('vps'), online: true }] },
    answers: { installed_fonts: [{ family: 'Consolas', mono: true }], resource_usage: null, ...flows.answers },
    names: { ...Object.fromEntries(world.CHATS.map((own) => [own.id, id(own.id)])), flows: { ...flows.ids, ...flows.runs } },
  };
}

const out = process.argv[2] ?? fileURLToPath(new URL('../workspaces/world.json', import.meta.url));
const served = await servePage(page_);
const browser = await chromium.launch({ channel: 'msedge' });
try {
  const page = await browser.newPage();
  await page.goto(`${served.address}test.html`);
  await page.waitForTimeout(500);
  const world = await page.evaluate(`(() => { S.pace = 0; startOver(true); return (${read})(); })()`);
  await writeFile(out, `${JSON.stringify(workspace(world), null, 1)}\n`);
  console.log(`${world.CHATS.length} chats, ${world.SESSIONS.length} sessions in ${out}`);
} finally {
  await browser.close();
  served.close();
}
