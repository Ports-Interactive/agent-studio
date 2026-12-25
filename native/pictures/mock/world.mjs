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

/** The page's clock stands at 11:58 of this day as it opens. */
const NOW = '2026-12-24T11:58:00-03:00';
const page_ = fileURLToPath(new URL('./page/', import.meta.url));

/** What the page holds, as plain data. */
const read = () => {
  const plain = (value) => JSON.parse(JSON.stringify(value, (key, own) => (typeof own === 'function' || key === 'beats' ? undefined : own)));
  const landscapes = Object.fromEntries(PROJECTS.map((own) => [own.id, landOf(own.id)]));
  const texts_ = Object.fromEntries(landscapes.tidepool.map(([path, lines]) => [path, fileLines(path, lines)]));
  const lines = Object.fromEntries(CHATS.flatMap((chat) => chat.changes).map((own) => [own.path, { from: own.fresh ? 1 : lineOf(own.path), fill: fileLines(own.path, 240) }]));
  const commits = Object.fromEntries(Object.values(PRS).flatMap((own) => own.commits).map((name) => [name, ((seedOf(name) * 7919) >>> 0).toString(16).slice(0, 7)]));
  return plain({ PLACES, PROJECTS, ACCOUNTS, MODELS, CHATS, SESSIONS, PRS, RESULTS, FLOWS, SCREEN_LIST, FEED: S.feed, DRAFTS: S.drafts, FILES, LAND: landscapes, TEXTS: texts_, LINES: lines, COMMITS: commits, SOURCE, READS, SKILLS, SERVERS, PLUGINS });
};
/** The pictures the chats have made, each as the page draws it. */
const draws = async () => {
  const box = document.body.appendChild(document.createElement('div')), all = {};
  for (const [name, own] of Object.entries(RESULTS)) {
    if (own.kind !== 'picture' || own.chart) continue;
    render(html`<${Drawn} id=${name} />`, box);
    const svg = box.querySelector('svg'), [width, height] = own.size.split(' × ').map((side) => +side * 0.8);
    svg.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
    svg.setAttribute('width', width);
    svg.setAttribute('height', height);
    const image = new Image();
    image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg.outerHTML)}`;
    await image.decode();
    const canvas = Object.assign(document.createElement('canvas'), { width, height });
    canvas.getContext('2d').drawImage(image, 0, 0, width, height);
    all[name] = { width, height, data: canvas.toDataURL('image/png').split(',')[1] };
    render(null, box);
  }
  box.remove();
  return all;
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

function workspace(world, drawn) {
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
  const pull = (own) => {
    const project = world.CHATS.find((chat) => chat.id === own.chat)?.p ?? 'tidepool';
    const standing = { ok: 'passed', run: 'runs', wait: 'waits', bad: 'failed' };
    const ended = own.state === 'open' ? undefined : timeOf(own.when, now - 17.5 * 3600e3);
    const began = (ended ?? now) - 600e3;
    return {
      url: `https://github.com/harborkeeper/${project}/pull/${own.id}`, number: own.id, title: own.title, body: own.body, state: own.state, draft: false, branch: own.branch, into: own.into,
      added: own.add, removed: own.del, files: 3, createdAt: iso(began), ...(ended ? { endedAt: iso(ended) } : {}), conflicts: false,
      checks: own.checks.map(([name, state, took]) => ({ name, standing: standing[state], ...(state === 'wait' ? {} : { began: iso(state === 'run' ? now - 12e3 : began) }), ...(state === 'ok' || state === 'bad' ? { ended: iso(began + took * 1000) } : {}) })),
      commits: own.commits.map((title) => ({ id: world.COMMITS[title], title })), notes: own.notes.map(([by, text]) => ({ by, text, at: iso(began + 300e3) })),
    };
  };
  /** A changed file with as many lines as the page says it has. */
  const patch = (own) => {
    const { from, fill } = world.LINES[own.path];
    const lines = [...(own.lines ?? [])];
    const count = (sign) => lines.filter((line) => line[0] === sign).length;
    for (let at = 40; count('+') < own.add; at++) lines.push(`+${fill[at % fill.length]}`);
    for (let at = 90; count('-') < own.del; at++) lines.unshift(`-${fill[at % fill.length]}`);
    const [added, removed] = [count('+'), count('-')], same = lines.length - added - removed;
    return { path: own.path, kind: own.fresh ? 'added' : 'modified', hunks: [{ oldStart: own.fresh ? 0 : from, oldLines: same + removed, newStart: from, newLines: same + added, lines }] };
  };
  const images = [], files = [];
  /** What a reply sent: its pictures, and each other file on its own. */
  const sent = (names, runId) => {
    const groups = [], group = (name, files_) => groups.push({ id: id(`group ${name}`), revision: 1, runId, toolId: `sent-${name}`, files: files_ });
    const pictures = names.filter((name) => world.RESULTS[name]?.kind === 'picture' && drawn[name]);
    if (pictures.length) {
      group(pictures[0], pictures.map((name, index) => {
        const { width, height, data } = drawn[name], own = world.RESULTS[name], bytes = Math.round(data.length * 0.75);
        images.push([{ toolId: `sent-${pictures[0]}`, index }, { mediaType: 'image/png', data, bytes }]);
        return { index, name: `${own.name}.png`, label: own.name, mediaType: 'image/png', bytes, width, height };
      }));
    }
    const cell = (own) => (/[",]/.test(own) ? `"${own.replaceAll('"', '""')}"` : own);
    for (const name of names) {
      const own = world.RESULTS[name], media = { table: 'text/csv', document: 'text/markdown', model: 'model/gltf-binary', sound: 'audio/wav' }[own?.kind];
      if (!media) continue;
      const text = own.rows?.map((row) => row.map(cell).join(',')).join('\n') ?? own.text?.join('\n\n');
      const data = Buffer.from(text ?? '').toString('base64'), bytes = text ? Buffer.byteLength(text) : { model: 2202010, sound: 705644 }[own.kind];
      if (text) files.push([{ toolId: `sent-${name}` }, { mediaType: media, data, bytes }]);
      group(name, [{ index: 0, name: own.name.replace('.xlsx', '.csv'), mediaType: media, bytes }]);
    }
    return groups;
  };
  const LIMITS = { h5: ['five_hour', '5-hour', 300], week: ['seven_day', 'Weekly', 10080], fable: ['fable_seven_day', 'Fable weekly', 10080, 'fable'], month: ['primary', '30-day', 43200] };
  const reading = (own) => ({
    checkedAt: now / 1000 - 40, provider: PROVIDER[own.agent],
    windows: Object.entries(own.used).map(([name, usedPercent]) => {
      const [limit, label, windowMinutes, model] = LIMITS[name];
      return { id: limit, label, usedPercent, windowMinutes, resetsAt: iso(now + (1 - own.even / 100) * windowMinutes * 60e3), ...(model ? { model } : {}) };
    }),
    credits: own.agent === 'Codex' ? { available: 3 } : null,
  });
  const tool = (call, chat, entry) => {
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
      agents: () => ({ category: 'agent', name: 'Agents', agents: chat.crew.filter((own) => own.reply === entry.id).map((own) => ({ id: own.id, name: own.name, status: own.t < own.secs ? 'running' : 'complete', task: own.asked, startMs: base.startMs, elapsedMs: Math.round(own.t * 1000), model: MODEL[own.m], reasoning: 'high', messages: own.steps.slice(0, Math.floor((own.t / own.secs) * own.steps.length) + 1).map((text, n, all) => ({ id: `${own.id}-${n}`, text, complete: n < all.length - 1 || own.t >= own.secs })), ...(own.t < own.secs ? {} : { result: own.found }) })) }),
    }[call.t];
    if (!made) return null;
    const own = { ...base, ...made() };
    return { type: 'activity', text: own.name, tool: own };
  };
  const reply = (entry, chat, at, running, nth) => {
    const blocks = [];
    for (const part of entry.parts) {
      if (part.k === 'say') blocks.push({ type: 'markdown', text: part.full ?? part.text });
      if (part.k === 'work')
        for (const call of part.calls) {
          if (call.t === 'think') blocks.push({ type: 'reasoning', id: call.id, revision: 1, text: call.text ?? '' });
          else {
            const block = tool(call, chat, entry);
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
    const runId = id(`run ${entry.id}`), last = !chat.log.slice(chat.log.indexOf(entry) + 1).some((own) => own.k === 'reply');
    // What it changed, by the call that did.
    const edits = chat.changes.filter((own) => own.reply === nth && !own.undone).map((own) => {
      const calls = entry.parts.filter((part) => part.k === 'work').flatMap((part) => part.calls);
      return { id: calls.findLast((call) => call.t === 'edit' && call.what === own.path)?.id ?? `edit ${own.path}`, files: [patch(own)] };
    });
    // What it made. What the chat has of no reply is of the last that ended.
    const told = chat.log.flatMap((own) => (own.k === 'reply' ? own.parts.filter((part) => part.k === 'made').flatMap((part) => part.ids) : []));
    const ended = chat.log.filter((own) => own.k === 'reply' && own.end).at(-1);
    const made = [...entry.parts.filter((part) => part.k === 'made').flatMap((part) => part.ids), ...(entry === ended ? chat.made.filter((name) => !told.includes(name)) : [])];
    const pages = made.filter((name) => world.RESULTS[name]?.kind === 'page').map((name) => ({ id: name, revision: world.RESULTS[name].v, title: world.RESULTS[name].name, language: 'html', source: (world.SOURCE[name] ?? world.SOURCE.notes).join('\n') }));
    const groups = sent(made, runId);
    // Its time, in order as the page has it, and by who spent it as the page shares that of the chat out.
    const line = entry.line ?? [], took = entry.end?.took ?? chat.since ?? 48, all = Object.values(chat.spent).reduce((sum, own) => sum + own, 0) || 1;
    const kinds = { model: 'thinking', tools: 'commands', hold: 'slot', rest: 'startup' }, names = [...new Set(line.map(([kind]) => kinds[kind]))];
    const spent = {};
    for (const [kind, own] of Object.entries(chat.spent)) if (own) spent[kinds[kind]] = Math.round((own / all) * took * 1000);
    const chapters = entry.parts.filter((part) => part.k === 'chapter');
    const cost = (entry.end?.cost ?? chat.run?.cost ?? 0) + (nth === 0 && entry.end ? Math.max(0, chat.cost - chat.log.reduce((sum, own) => sum + (own.end?.cost ?? 0), 0)) : 0);
    const tokens = last ? chat.ctx * 1000 : 40e3;
    return {
      ...(edits.length ? { fileChanges: { revision: 1, edits } } : {}), ...(pages.length ? { artifacts: pages } : {}), ...(groups.length ? { laterSentFiles: groups } : {}),
      ...(line.length ? { timeSpent: { version: 1, revision: 1, runId, spent, timeline: { kinds: names, runs: line.flatMap(([kind, from, to]) => [names.indexOf(kinds[kind]), Math.round((to - from) * 1000)]) }, steps: chapters.map((own) => ({ at: Math.round(own.from * 1000), title: own.title })) } } : {}),
      usage: { revision: 1, scope: 'reply', model: MODEL[entry.m ?? chat.m], input: Math.round(tokens * 9), cachedInput: Math.round(tokens * 8.2), output: Math.round(took * 60), contextInput: Math.round(tokens), contextWindow: 1e6, compactWindow: 400e3, compactAt: 368e3, costUsd: cost, costFrom: 0 },
      id: id(entry.id), role: 'assistant', blocks, status: stopped ? 'error' : running ? 'running' : 'complete', createdAt: iso(at), runId,
      settings: settings({ ...chat, m: entry.m ?? chat.m, a: entry.a ?? chat.a }), modelName: world.MODELS[entry.m ?? chat.m].name, executionLabel: 'Desktop / Windows',
      ...(running && !stopped ? {} : { durationMs: Math.round((entry.end?.took ?? 48) * 1000) }), ...(questions.length ? { questions } : {}),
      ...(failed ? { error: failed.text } : {}), ...(limited ? { usageLimit: { text: "You've hit your weekly limit" }, autoContinue: { at: iso(now + 3.4 * 3600e3), changedAt: iso(at) } } : {}),
      ...(entry.end?.steps ? { plan: { revision: 1, steps: entry.end.steps.map(([title], n) => ({ id: `${n}`, title, status: 'complete' })) } } : {}),
      ...(chat.steps && running ? { plan: { revision: 1, steps: chat.steps.map(([title, state], n) => ({ id: `${n}`, title, status: state === 'done' ? 'complete' : state === 'now' ? 'running' : 'pending' })) } } : {}),
    };
  };
  const conversations = [];
  const place = new Map();
  for (const chat of world.CHATS) {
    const messages = [];
    let last = now - 3600e3, replies = 0;
    chat.log.forEach((entry, index) => {
      const at = chat.run && index >= chat.log.length - 2 ? now - Math.max(1, Math.round(chat.since)) * 1000 : timeOf(entry.at, now - 3600e3);
      if (entry.k === 'mail' && entry.way !== 'out') messages.push({ id: id(entry.id ?? `${chat.id} ${index}`), role: 'user', blocks: [{ type: 'markdown', text: entry.text }], status: 'complete', createdAt: iso(at), fromChat: { chatId: id(entry.with), name: world.CHATS.find((own) => own.id === entry.with)?.title ?? '' } });
      if (entry.k === 'me' || entry.k === 'mine') messages.push({ id: id(entry.id ?? `${chat.id} ${index}`), role: 'user', blocks: [{ type: 'markdown', text: entry.text }], status: 'complete', createdAt: iso(at) });
      if (entry.k === 'reply') messages.push(reply(entry, chat, at, !entry.end && !!chat.run, replies++));
      last = at;
    });
    conversations.push({
      id: id(chat.id), title: chat.title, titleStatus: 'generated', settings: settings(chat), location: location(chat.p), createdAt: iso(last - 60e3), updatedAt: iso(last), messages,
      ...(chat.in === 'history' ? { archived: true } : {}), ...(chat.under ? { startedBy: { chatId: id(chat.under) } } : {}),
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
  const accounts = Object.values(world.ACCOUNTS);
  const connections = accounts.flatMap((own) => own.on.map((on) => ({ id: connection(own.id, on), environmentId: id(envs[on]), accountId: id(own.id), profile: own.name.includes('CLI login') ? 'existing' : 'isolated' })));
  const statuses = Object.fromEntries(connections.map((own) => {
    const account = accounts.find((one) => id(one.id) === own.accountId);
    return [own.id, { id: PROVIDER[account.agent], installed: true, version: '1.2.3', auth: 'ready', detail: 'Signed in', location: 'Windows', account: account.name }];
  }));
  const pulls = Object.values(world.PRS).filter((own) => world.CHATS.some((chat) => chat.prs.includes(own.id)));
  const near = (path) => ({ request: { path } });
  // Each of the project's files as its text stands now, with what the chats changed in it.
  const texts = Object.fromEntries(Object.entries(world.TEXTS).map(([path, lines]) => {
    const own = world.CHATS.flatMap((chat) => chat.changes).find((one) => one.path === path);
    if (!own) return [path, lines];
    const [hunk] = patch(own).hunks, now = hunk.lines.filter((line) => line[0] !== '-').map((line) => line.slice(1));
    const all = lines.concat(Array(Math.max(0, hunk.newStart - 1 - lines.length)).fill(''));
    all.splice(hunk.newStart - 1, now.length, ...now);
    return [path, all];
  }));
  const inventory = (() => {
    const bytes = (text) => Math.round(parseFloat(text) * (text.includes('KB') ? 1024 : 1));
    const entry = (kind, name, scope, more = {}) => ({ name, path: `C:\\Users\\harbor\\.claude\\${kind}\\${name}`, kind, scope, status: 'reported', detail: '', ...more });
    return [
      ...world.READS.Instructions.map(([name, scope, size]) => entry('instructions', name, scope, { bytes: bytes(size), chars: bytes(size) })),
      ...world.SKILLS.map(([name, scope, about, on]) => entry('skills', name, scope, { detail: about, status: on ? 'reported' : 'disabled' })),
      ...world.SERVERS.map(([name, scope, state]) => entry('mcps', name, scope, { status: state === 'Connected' ? 'connected' : 'needsAuth' })),
      ...world.READS.Memories.map(([name, about, size]) => entry('memories', name, 'Project', { detail: about, bytes: bytes(size), chars: bytes(size) })),
      ...world.READS.Hooks.map(([when, name, scope]) => entry('hooks', name, scope, { detail: when })),
      ...world.PLUGINS.map(([name, version, on]) => entry('plugins', name, 'User', { detail: version, status: on ? 'reported' : 'disabled' })),
    ];
  })();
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
    accounts: { clis: ['claude', 'codex', 'gemini'].map((own) => ({ id: own, installed: true, version: '1.2.3', auth: 'ready', detail: 'Signed in', location: 'Windows' })), statuses, usage: Object.fromEntries(accounts.flatMap((own) => own.on.map((on) => [connection(own.id, on), reading(own)]))) },
    answers: {
      installed_fonts: [{ family: 'Consolas', mono: true }], resource_usage: null,
      background_work: world.CHATS.filter((own) => own.back.length).map((own) => {
        const last = own.log.filter((entry) => entry.k === 'reply').at(-1);
        return { conversationId: id(own.id), monitored: false, runs: own.back.map((run) => ({ id: run.id, runId: id(`run ${last?.id}`), kind: 'command', label: run.name, elapsedMs: Math.round(run.t * 1000) })) };
      }),
      manage_pulls: { $by: [
        ...world.CHATS.filter((own) => own.p).map((own) => [
          { request: { op: 'list', path: projects.get(own.p).path, since: conversations.find((one) => one.id === id(own.id)).createdAt } },
          { branch: own.branch, pulls: pulls.filter((one) => own.prs.includes(one.id)).map(pull) },
        ]),
        [{ request: { op: 'list' } }, { branch: 'main', pulls: [] }],
        ...pulls.map((own) => [{ request: { op: 'files', url: pull(own).url } }, (world.CHATS.find((chat) => chat.id === own.chat)?.changes ?? []).slice(0, 6).map((one) => ({ ...patch(one), added: one.add, removed: one.del }))]),
      ] },
      read_project: { $by: [
        ...Object.entries(texts).map(([file, lines]) => [{ request: { op: 'read', file } }, lines.join('\n')]),
        ...world.PROJECTS.map((own) => [near(own.path), world.LAND[own.id]]),
      ] },
      read_tool_output_image: { $by: images }, read_tool_output_file: { $by: files },
      read_context: { provider: 'claude', model: 'opus', checkedAt: now - 60e3, execution: 'Windows', folder: '', profile: '', entries: inventory },
    },
    names: Object.fromEntries(world.CHATS.map((own) => [own.id, id(own.id)])),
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
  const drawn = await page.evaluate(`(${draws})()`);
  await writeFile(out, `${JSON.stringify(workspace(world, drawn), null, 1)}\n`);
  console.log(`${world.CHATS.length} chats, ${world.SESSIONS.length} sessions in ${out}`);
} finally {
  await browser.close();
  served.close();
}
