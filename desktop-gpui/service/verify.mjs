// No installed service, command-line provider, operating-system credential
// store or preexisting profile participates in these checks.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomUUID, randomBytes } from 'node:crypto';
import { once } from 'node:events';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { build, environment } from '../host/tests/qa.mjs';
import { fixture, testDevice } from '../relay-client/tests/fixture.mjs';

const folder = dirname(fileURLToPath(import.meta.url));
const windows = process.platform === 'win32';
const gpui = process.argv.includes('--gpui');
const renderer = process.argv.includes('--renderer')
  ? (await import('playwright')).chromium.executablePath()
  : undefined;
if (renderer)
  assert(existsSync(renderer), 'Install the isolated Playwright Chromium browser first.');
const release = process.argv.includes('--release');
const target = resolve(
  process.env.CARGO_TARGET_DIR ?? (gpui ? join(folder, '../target') : join(folder, 'target')),
);
const program = join(
  target,
  release ? 'release' : 'debug',
  (gpui ? 'studio-gpui' : 'studio-service') + (windows ? '.exe' : ''),
);
if (!gpui) {
  const args = ['build', '--locked', ...(release ? ['--release'] : [])];
  const proc = spawn('cargo', args, { cwd: folder, stdio: 'inherit', windowsHide: true });
  assert.equal((await once(proc, 'exit'))[0], 0);
}
if (renderer) {
  const tmp = join(folder, 'target', 'renderer-test');
  mkdirSync(tmp, { recursive: true });
  const check = spawn(
    'cargo',
    ['test', '--locked', '--lib', 'isolated_browser_accepts', '--', '--ignored'],
    {
      cwd: folder,
      windowsHide: true,
      stdio: 'inherit',
      env: { ...process.env, STUDIO_RENDER_TEST: renderer, TEMP: tmp, TMP: tmp, TMPDIR: tmp },
    },
  );
  assert.equal((await once(check, 'exit'))[0], 0);
}
const executables = await build();
const parent = join(folder, 'target');
mkdirSync(parent, { recursive: true });
const area = realpathSync(mkdtempSync(join(parent, 'verify-')));
const profile = join(area, 'profile');
const cli = join(area, 'cli');
const files = join(cli, 'service');
const key = join(files, 'relay-key');
const clean = environment(area);
for (const path of [clean.APPDATA, clean.LOCALAPPDATA, clean.HOME, profile]) mkdirSync(path);
const child = spawn(executables.get('journeys'), ['--stage', cli], {
  cwd: area,
  stdio: ['ignore', 'ignore', 'inherit'],
  windowsHide: true,
  env: clean,
});
assert.equal((await once(child, 'exit'))[0], 0);
mkdirSync(files);
writeFileSync(join(files, '.studio-service-fixture'), '', { flag: 'wx' });
writeFileSync(join(cli, '.studio-recovery'), '', { flag: 'wx' });
writeFileSync(join(profile, '.studio-gpui'), 'agent-studio/2\n', { flag: 'wx' });
writeFileSync(join(profile, '.studio-qa'), '', { flag: 'wx' });

const relay = await fixture();
const peer = testDevice(relay);
const otherKey = randomBytes(32).toString('hex');
writeFileSync(key, otherKey + '\n', { flag: 'wx', mode: 0o600 });
const env = {
  ...clean,
  STUDIO_GPUI_PROFILE: profile,
  STUDIO_GPUI_TEST_CLI_DIR: cli,
  STUDIO_HOST_MUST_NOT_INHERIT: 'fixture',
  AGENT_STUDIO_SERVER: '1',
  AGENT_STUDIO_RELAY_URL: relay.origin,
  CREDENTIALS_DIRECTORY: files,
  AGENT_STUDIO_COMPUTER_NAME: 'Quiet test server',
};
const children = new Set();
function checkNoSecrets(data) {
  assert(
    !data.includes(relay.key) && !data.includes(otherKey),
    'A synthetic pairing key escaped the service.',
  );
}
function start(overrides = {}, args = []) {
  const app = spawn(program, args, {
    cwd: area,
    windowsHide: true,
    env: { ...env, ...overrides },
    stdio: ['pipe', 'pipe', 'pipe'],
  });
  children.add(app);
  let stdout = '',
    stderr = '';
  app.stdout.setEncoding('utf8').on('data', (s) => (stdout += s));
  app.stderr.setEncoding('utf8').on('data', (s) => (stderr += s));
  app.stdin.on('error', () => {});
  const result = once(app, 'close').then(([code]) => {
    children.delete(app);
    checkNoSecrets(stdout + stderr);
    return { code, stdout, stderr };
  });
  return {
    app,
    result,
    stop: async () => {
      app.stdin.end('stop\n');
      const out = await result;
      assert.equal(out.code, 0, 'The test service did not shut down cleanly.');
      assert.equal(out.stdout, '');
    },
  };
}
async function until(read, label) {
  const end = Date.now() + 45_000;
  while (Date.now() < end) {
    const value = await read();
    if (value) return value;
    await sleep(80);
  }
  throw new Error('Service check timed out waiting for ' + label);
}
async function fail(overrides) {
  const { result } = start(overrides);
  assert.equal((await result).code, 1);
}
function json(file) {
  return JSON.parse(readFileSync(file, 'utf8'));
}
function disk(id) {
  const meta = json(join(profile, 'workspace.json'));
  const row = meta.chats.find((c) => c.id === id);
  return row && json(join(profile, 'chats', row.file));
}
function calls() {
  let total = 0;
  for (const file of readdirSync(profile, { recursive: true }).filter((file) =>
    file.endsWith('fixture.jsonl'),
  )) {
    for (const line of readFileSync(join(profile, file), 'utf8')
      .trim()
      .split('\n')
      .filter(Boolean)) {
      if (JSON.parse(line).method === 'turn/start') total++;
    }
  }
  return total;
}
async function online(environment) {
  const peers = await peer.call('v1/heartbeat', {
    environmentId: peer.environment,
    running: [],
    connections: [],
  });
  return peers.find(
    (p) => p.environmentId === environment && p.online && p.features?.includes('server'),
  );
}
async function patch(upsert, meta) {
  const { revision } = await peer.call('v1/state/revision');
  return peer.call('v1/state/patch', { revision, upsert, remove: [], ...(meta && { meta }) });
}
async function read(id) {
  return (await peer.call('v1/state/chats', { ids: [id] })).chats[0];
}
async function exercise(environment, connection) {
  const settings = {
    provider: 'codex',
    model: '',
    reasoning: '',
    instructions: '',
    connectionId: connection,
  };
  const at = new Date().toISOString();
  const run = randomUUID();
  const text = '[usage-live] CLI TEST MESSAGE 1';
  const assistant = {
    id: randomUUID(),
    role: 'assistant',
    status: 'running',
    settings,
    runId: run,
    createdAt: at,
    blocks: [],
  };
  const chat = {
    id: randomUUID(),
    title: 'Unattended relay',
    settings,
    createdAt: at,
    updatedAt: at,
    messages: [
      {
        id: randomUUID(),
        role: 'user',
        status: 'complete',
        createdAt: at,
        blocks: [{ type: 'markdown', text }],
      },
      assistant,
    ],
  };
  const request = {
    agent: settings,
    runId: run,
    conversationId: chat.id,
    assistantId: assistant.id,
    messages: [{ role: 'user', text }],
  };
  const submit = (id, method, args) =>
    peer.call('v1/jobs', { source: peer.environment, target: environment, id, method, args });
  const terminal = (id) =>
    until(async () => {
      const row = await peer.call('v1/jobs/' + id);
      return ['error', 'complete', 'cancelled'].includes(row.status) && row;
    }, 'a terminal reply');
  await patch([chat]);
  await submit(run, 'run', { request, connectionId: connection });
  const result = await terminal(run);
  assert.equal(result.status, 'complete');
  assert(result.events.some((e) => e.kind === 'text' && e.text === 'Codex answer'));
  await until(
    async () => (await read(chat.id))?.messages.at(-1)?.status === 'complete',
    'the reply checkpoint',
  );
  assert.equal(disk(chat.id).messages.at(-1).blocks.at(-1).text, 'Codex answer');
  assert.equal(calls(), 1);
  const stale = randomUUID();
  await submit(stale, 'run', { request: { ...request, runId: stale }, connectionId: connection });
  assert.equal((await terminal(stale)).status, 'error');
  const wrong = randomUUID();
  await submit(wrong, 'models', { connectionId: randomUUID(), provider: 'codex' });
  assert.equal((await terminal(wrong)).status, 'error');
  assert.equal(calls(), 1, 'Neither stale nor wrong-account requests can dispatch a reply.');
  return chat;
}

async function accountChanges(environment, connection) {
  const id = connection.id;
  const snapshot = () => json(join(profile, 'workspace.json')).rest.fleet;
  const login = (fleet) => fleet.connections.find((c) => c.id === id);
  const hasStatus = (host) =>
    host?.connections.some((c) => c.connectionId === id && c.auth === 'ready');
  const meter = (host) => host?.accountUpdates?.find((update) => update.connectionId === id);
  const previous = await until(
    async () => meter(await online(environment)),
    'the service account meter',
  );
  assert(previous.snapshot.windows.some((w) => w.usedPercent === 43));
  const original = login(snapshot());
  const edit = async (change) => {
    const { meta } = await peer.call('v1/state/meta');
    const row = login(meta.fleet);
    const account = meta.fleet.accounts.find((a) => a.id === row.accountId);
    change(row, account);
    assert(!(await patch([], meta)).conflict);
  };
  const hold = join(cli, 'hold-save_workspace_patch');
  const held = join(cli, 'held-save_workspace_patch');
  const whileSaving = async (change, check) => {
    writeFileSync(hold, '', { flag: 'wx' });
    try {
      await edit(change);
      await until(() => existsSync(held), 'the pending profile change');
      const observed = await until(async () => {
        const host = await online(environment);
        return host && !hasStatus(host) && host;
      }, 'retirement of the previous profile before saving');
      check(observed);
    } finally {
      rmSync(hold, { force: true });
      rmSync(held, { force: true });
    }
    return until(async () => {
      const current = await online(environment);
      return hasStatus(current) && current;
    }, 'the replacement profile after saving');
  };

  const contextEdit = (row) => {
    if (row.sharedContext === 'none') delete row.sharedContext;
    else row.sharedContext = 'none';
  };
  const context = await whileSaving(contextEdit, (host) => {
    assert.equal(login(snapshot()).sharedContext, original.sharedContext);
    assert.equal(meter(host)?.epoch, previous.epoch);
  });
  assert.notEqual(login(snapshot()).sharedContext, original.sharedContext);
  assert.equal(meter(context)?.epoch, previous.epoch);

  const next = randomUUID();
  const switched = await whileSaving(
    (row, owner) => {
      row.accountId = next;
      owner.id = next;
    },
    (host) => {
      assert.equal(login(snapshot()).accountId, original.accountId);
      assert.equal(meter(host), undefined);
    },
  );
  assert.equal(login(snapshot()).accountId, next);
  assert.notEqual(meter(switched)?.epoch, previous.epoch);
  await edit((row, owner) => {
    contextEdit(row);
    row.accountId = original.accountId;
    owner.id = original.accountId;
  });
  await until(async () => {
    const host = await online(environment);
    return login(snapshot()).accountId === original.accountId && hasStatus(host);
  }, 'the original account to be checked again');
  assert.equal(calls(), 1, 'A profile edit must never dispatch another turn.');
  console.log('Service profile checks waited for disk and kept limits on context edits only.');
}

async function queue(chat) {
  const { meta } = await peer.call('v1/state/meta');
  const message = {
    id: randomUUID(),
    at: new Date().toISOString(),
    from: peer.environment,
    conversationId: chat.id,
    text: 'CLI TEST MESSAGE 2',
  };
  meta.queuedMessages = [message];
  await patch([], meta);
  const saved = await until(async () => {
    const updated = await read(chat.id);
    return (
      updated?.messages.length === 4 && updated.messages.at(-1)?.status === 'complete' && updated
    );
  }, 'a queued message from a disconnected sender');
  assert.equal(saved.messages[2].blocks[0].text, message.text);
  assert.equal(saved.messages[3].blocks.at(-1).text, 'Codex answer');
  assert.equal(disk(chat.id).messages[3].id, saved.messages[3].id);
  await until(async () => {
    const { meta } = await peer.call('v1/state/meta');
    return !meta.queuedMessages?.some((q) => q.id === message.id);
  }, 'queue acknowledgement');
  assert.equal(calls(), 2);
}

async function interruption(environment, settings) {
  const time = new Date().toISOString();
  const text = '[hold] wait for cancellation';
  const id = randomUUID();
  const target = randomUUID();
  const assistant = randomUUID();
  const chat = {
    id: target,
    title: 'Test cancellation',
    settings,
    createdAt: time,
    updatedAt: time,
    messages: [
      {
        id: randomUUID(),
        role: 'user',
        status: 'complete',
        createdAt: time,
        blocks: [{ type: 'markdown', text }],
      },
      {
        id: assistant,
        role: 'assistant',
        status: 'running',
        settings,
        runId: id,
        createdAt: time,
        blocks: [],
      },
    ],
  };
  await patch([chat]);
  const request = {
    agent: settings,
    conversationId: target,
    assistantId: assistant,
    runId: id,
    messages: [{ role: 'user', text }],
  };
  await peer.call('v1/jobs', {
    source: peer.environment,
    target: environment,
    id,
    method: 'run',
    args: { request, connectionId: settings.connectionId },
  });
  await until(
    async () =>
      (await peer.call('v1/jobs/' + id)).events?.some((e) => e.text === 'Waiting for input'),
    'a held turn',
  );
  assert.equal(calls(), 3);
  const count = relay.counts.get('POST /v1/heartbeat') ?? 0;
  relay.offline = true;
  try {
    await until(() => relay.counts.get('POST /v1/heartbeat') > count, 'a failed heartbeat');
  } finally {
    relay.offline = false;
  }
  await peer.call('v1/jobs/' + id + '/cancel', {});
  await until(
    async () => (await peer.call('v1/jobs/' + id)).status === 'cancelled',
    'confirmed cancellation',
  );
  await until(
    async () => (await read(target))?.messages.at(-1)?.status === 'cancelled',
    'the cancelled checkpoint',
  );
  assert.equal(disk(target).messages.at(-1).status, 'cancelled');
  assert.equal(calls(), 3, 'A transient outage while running must not launch a new turn.');
}

async function viewsJob(environment, args) {
  const id = randomUUID();
  await peer.call('v1/jobs', {
    source: peer.environment,
    target: environment,
    id,
    method: 'toolOutputModelViews',
    args,
  });
  return until(async () => {
    const row = await peer.call('v1/jobs/' + id);
    return ['error', 'complete', 'cancelled'].includes(row.status) && row;
  }, 'a model view response');
}
async function unavailableRenderer(environment, settings) {
  const time = new Date().toISOString();
  const text = '[models]';
  const id = randomUUID();
  const conversationId = randomUUID();
  const assistantId = randomUUID();
  await patch([
    {
      id: conversationId,
      title: 'Two small models',
      settings,
      createdAt: time,
      updatedAt: time,
      messages: [
        {
          id: randomUUID(),
          role: 'user',
          status: 'complete',
          createdAt: time,
          blocks: [{ type: 'markdown', text }],
        },
        {
          id: assistantId,
          role: 'assistant',
          status: 'running',
          settings,
          runId: id,
          createdAt: time,
          blocks: [],
        },
      ],
    },
  ]);
  const request = {
    agent: settings,
    conversationId,
    assistantId,
    runId: id,
    messages: [{ role: 'user', text }],
  };
  await peer.call('v1/jobs', {
    source: peer.environment,
    target: environment,
    id,
    method: 'run',
    args: { request, connectionId: settings.connectionId },
  });
  const files = await until(async () => {
    const row = await peer.call('v1/jobs/' + id);
    assert.notEqual(row.status, 'error');
    return row.status === 'complete' && row.events.find((e) => e.kind === 'sentfiles')?.sentFiles;
  }, 'a real retained model pair');
  const args = { connectionId: settings.connectionId, runId: id, toolId: files.toolId, index: 0 };
  const disabled = await viewsJob(environment, args);
  assert.equal(disabled.status, 'error');
  assert.match(disabled.error, /configured Chromium/);
  await until(
    async () => (await read(conversationId))?.messages.at(-1)?.status === 'complete',
    'the model pair checkpoint',
  );
  return args;
}
async function modelPictures(environment, args) {
  const rendered = await viewsJob(environment, args);
  assert.equal(rendered.status, 'complete', rendered.error);
  const images = rendered.result.views;
  assert.equal(images.length, 8);
  assert(new Set(images.map((view) => view.data)).size > 1);
  for (const view of images) {
    assert.equal(view.width, 1600);
    assert.equal(view.height, 1600);
    assert(['image/webp', 'image/png'].includes(view.mediaType));
    const raw = Buffer.from(view.data, 'base64');
    assert.equal(raw.length, view.bytes);
    if (view.mediaType === 'image/webp') assert.equal(raw.subarray(8, 12).toString(), 'WEBP');
  }
  return images;
}

function emptyChat(provider, connectionId) {
  const createdAt = new Date().toISOString();
  return {
    id: randomUUID(),
    title: 'Service schedule ' + provider,
    createdAt,
    updatedAt: createdAt,
    settings: { provider, connectionId, model: '', reasoning: '', instructions: '' },
    messages: [],
  };
}

async function automaticTurns(environment, codex) {
  const { meta } = await peer.call('v1/state/meta');
  const account = meta.fleet.accounts.find((a) => a.provider === 'claude');
  const claude = meta.fleet.connections.find(
    (c) => c.accountId === account.id && c.environmentId === environment,
  );
  const stopped = emptyChat('codex', codex);
  const cached = emptyChat('claude', claude.id);
  assert(!meta.queuedMessages?.length);
  relay.counts.clear();
  const first = start();
  await until(() => relay.counts.get('POST /v1/heartbeat'), 'the schedule host');
  await until(async () => {
    const present = (await online(environment))?.connections ?? [];
    return [codex, claude.id].every((id) =>
      present.some((c) => c.connectionId === id && c.auth === 'ready'),
    );
  }, 'both scheduling accounts');
  for (const [chat, text] of [
    [cached, 'A cached conversation'],
    [stopped, '[limit] Wait for the next reset'],
  ]) {
    const id = randomUUID(),
      assistantId = randomUUID(),
      createdAt = new Date().toISOString();
    chat.messages = [
      {
        id: randomUUID(),
        role: 'user',
        status: 'complete',
        createdAt,
        blocks: [{ type: 'markdown', text }],
      },
      {
        id: assistantId,
        role: 'assistant',
        status: 'running',
        settings: chat.settings,
        runId: id,
        createdAt,
        blocks: [],
      },
    ];
    assert(!(await patch([chat])).conflict);
    const request = {
      agent: chat.settings,
      runId: id,
      conversationId: chat.id,
      assistantId,
      messages: [{ role: 'user', text }],
    };
    await peer.call('v1/jobs', {
      source: peer.environment,
      target: environment,
      id,
      method: 'run',
      args: { connectionId: chat.settings.connectionId, request },
    });
    await until(
      async () => ['complete', 'error'].includes((await read(chat.id))?.messages[1]?.status),
      'a provider reply',
    );
  }
  const limited = await until(async () => {
    const c = await read(stopped.id);
    return c?.messages[1]?.autoContinue?.at && c;
  }, 'a scheduled reset after the provider usage error');
  const idle = await read(cached.id);
  const failure = limited.messages[1];
  assert.equal(failure.status, 'error');
  assert(failure.usageLimit.text.includes('usage limit'));
  assert(Date.parse(failure.autoContinue.at) > Date.now());
  assert.equal(calls(), 6);
  assert.equal(idle.messages[1].status, 'complete');
  assert.deepEqual(idle.messages[1].settings, idle.settings);
  await first.stop();

  // Advance the reset in disposable histories only. Clones have independent
  // message IDs and no copied session identity. The original stays in the future.
  const past = new Date(Date.now() - 2000).toISOString();
  const examples = [{}, { held: true }, { off: true }, {}].map((flags, n) => {
    const chat = emptyChat('codex', codex);
    chat.messages = [
      {
        id: randomUUID(),
        role: 'user',
        status: 'complete',
        createdAt: past,
        blocks: [{ type: 'markdown', text: 'Synthetic reset ' + n }],
      },
      {
        id: randomUUID(),
        role: 'assistant',
        status: 'error',
        settings: chat.settings,
        createdAt: past,
        blocks: [],
        usageLimit: failure.usageLimit,
        autoContinue: { changedAt: past, at: past, ...flags },
      },
    ];
    if (n === 3) chat.archived = true;
    return chat;
  });
  const [resume, held, off, archived] = examples;
  const reply = idle.messages[1];
  reply.usage.cache = { at: new Date(Date.now() - 54 * 60_000 - 1000).toISOString(), ttl: 3600 };
  reply.usage.contextInput = 200000;
  reply.usage.revision++;
  assert(!(await patch([...examples, idle])).conflict);

  // Only this machine's offline preference enables idle compaction.
  assert(existsSync(join(profile, '.studio-qa')));
  const path = realpathSync(join(profile, 'workspace.json'));
  assert.equal(dirname(path), realpathSync(profile));
  const index = json(path);
  assert.equal(index.version, 4);
  index.rest.preferences.idleCompactTokens = 200000;
  writeFileSync(path, JSON.stringify(index));

  const next = start();
  const after = async (chat) => {
    const found = await read(chat.id);
    return found?.messages[3]?.status === 'complete' && found;
  };
  const continued = await until(() => after(resume), 'one automatic continuation');
  const compacted = await until(() => after(idle), 'one scheduled idle compaction');
  assert.equal(continued.messages[2].sentBy, 'limit');
  assert.equal(continued.messages[2].blocks[0].text, 'Continue where you left off.');
  assert.equal(continued.messages[3].blocks.at(-1).text, 'Codex answer');
  assert.equal(compacted.updatedAt, idle.updatedAt);
  assert.equal(compacted.messages[2].blocks[0].text, '/compact');
  assert.equal(compacted.messages[2].idleCompact, true);
  assert.equal(compacted.messages[3].idleCompact, true);
  assert(
    compacted.messages[3].compact &&
      compacted.messages[3].compactions.some((c) => c.status === 'complete'),
  );
  await until(
    async () => (await read(archived.id)).messages[1].autoContinue.held,
    'hold an archived conversation at reset',
  );
  for (const c of [held, off, archived, limited]) {
    assert.equal((await read(c.id)).messages.length, 2);
    assert.equal(disk(c.id).messages.length, 2);
  }
  assert.equal(calls(), 7);
  for (const c of [compacted, continued]) assert.equal(disk(c.id).messages[3].id, c.messages[3].id);
  assert(!JSON.stringify((await peer.call('v1/state/meta')).meta).includes('idleCompactTokens'));
  await next.stop();
  console.log(
    'A limit reset resumed exactly once. Held, stopped and archived replies stayed idle. Local Claude cache compaction passed.',
  );
}

function comparison(meta, connections, overrides = {}) {
  const chats = connections.map((connection, n) => {
    const chat = emptyChat('codex', connection);
    chat.title = 'Service comparison';
    chat.messages = [
      {
        id: randomUUID(),
        role: 'user',
        status: 'complete',
        createdAt: chat.createdAt,
        blocks: [{ type: 'markdown', text: 'Compare the synthetic examples' }],
      },
    ];
    if (n === 0)
      chat.messages.push({
        id: randomUUID(),
        runId: randomUUID(),
        role: 'assistant',
        settings: chat.settings,
        status: 'running',
        blocks: [],
        createdAt: chat.createdAt,
      });
    return chat;
  });
  const now = new Date().toISOString();
  (meta.comparisons ??= []).push({
    id: randomUUID(),
    createdAt: now,
    at: now,
    isolation: 'standalone',
    oneAtATime: true,
    runs: chats.map((c) => ({ conversationId: c.id })),
    ...overrides,
  });
  return chats;
}

async function sequentialComparisons(environment, connection) {
  const count = calls();
  // An old, already completed comparison is still waiting when restored.
  // A cold load alone never constitutes a new completion.
  const { meta } = await peer.call('v1/state/meta');
  const computerId = randomUUID();
  const remote = randomUUID();
  meta.fleet.computers.push({ id: computerId, name: 'Other fixture' });
  meta.fleet.environments.push({
    id: peer.environment,
    name: 'Remote',
    platform: 'linux',
    computerId,
  });
  meta.fleet.connections.push({
    id: remote,
    environmentId: peer.environment,
    accountId: connection.accountId,
    profile: connection.profile,
  });
  const cold = comparison(meta, [remote, connection.id]);
  cold[0].messages[1].status = 'complete';
  assert(!(await patch(cold, meta)).conflict);
  relay.counts.clear();
  const first = start();
  await until(() => relay.counts.get('POST /v1/heartbeat'), 'the comparison service');
  await until(
    async () =>
      disk(cold[1].id) &&
      (await online(environment))?.connections.some(
        (c) => c.connectionId === connection.id && c.auth === 'ready',
      ),
    'restore comparison history',
  );

  // Publish four active remote leads. Only one comparison is sequential,
  // intact and waiting on this computer. It has two successive local turns.
  const current = (await peer.call('v1/state/meta')).meta;
  const serial = comparison(current, [remote, connection.id, connection.id]);
  const elsewhere = comparison(current, [remote, remote, connection.id]);
  const parallel = comparison(current, [remote, connection.id], { oneAtATime: false });
  const removed = comparison(current, [remote, connection.id], {
    removed: new Date().toISOString(),
  });
  const groups = [serial, elsewhere, parallel, removed];
  assert(!(await patch(groups.flat(), current)).conflict);
  await until(
    () => groups.every((g) => disk(g[0].id)?.messages[1]?.status === 'running'),
    'observed live comparison leads',
  );
  assert.equal(calls(), count);
  const leads = groups.map(([lead]) => {
    lead.messages[1].status = 'complete';
    lead.messages[1].blocks = [{ type: 'markdown', text: 'Result from the other fixture' }];
    lead.updatedAt = new Date().toISOString();
    return lead;
  });
  assert(!(await patch(leads)).conflict);
  for (const expected of serial.slice(1)) {
    const final = await until(async () => {
      const found = await read(expected.id);
      return found?.messages[1]?.status === 'complete' && found;
    }, 'a local sequential comparison result');
    assert.equal(final.messages.length, 2);
    assert.equal(final.messages[1].blocks.at(-1).text, 'Codex answer');
    assert.equal(disk(expected.id).messages[1].id, final.messages[1].id);
  }
  const waiting = [cold[1], elsewhere[1], elsewhere[2], parallel[1], removed[1]];
  for (const chat of waiting) {
    assert.equal(disk(chat.id).messages.length, 1);
    assert.equal((await read(chat.id)).messages.length, 1);
  }
  assert.equal(calls(), count + 2);
  await first.stop();

  // Replay the exact same terminal rows through a fresh process.
  assert(!(await patch(leads)).conflict);
  relay.counts.clear();
  const restored = start();
  await until(() => relay.counts.get('POST /v1/heartbeat'), 'a fresh comparison host');
  await until(
    async () =>
      (await online(environment))?.connections.some(
        (c) => c.connectionId === connection.id && c.auth === 'ready',
      ),
    'the restored local comparison account',
  );
  await restored.stop();
  assert.equal(calls(), count + 2);
  for (const chat of waiting) assert.equal(disk(chat.id).messages.length, 1);
  console.log(
    'Sequential comparisons advanced across computers, preserved ownership and never replayed history.',
  );
}

async function workflow(environment, connectionId) {
  const now = new Date().toISOString();
  const name = 'Create a note';
  const definition = randomUUID();
  const id = randomUUID();
  const node = (key, type, config, index) => ({
    id: key,
    key,
    type,
    config,
    position: { x: 0, y: index * 160 },
    title: key,
    onError: 'stop',
    retries: 0,
    retryDelay: 30,
    notes: '',
  });
  const edge = (source, target) => ({ id: randomUUID(), source, target, sourcePort: 'out' });
  const graph = {
    nodes: [
      node('start', 'start', { trigger: 'manual', inputs: [] }, 0),
      node('write', 'agent', { provider: 'codex', connectionId, prompt: 'CLI TEST MESSAGE 3' }, 1),
      node('finish', 'end', { status: 'completed', output: 'Note: {{write.output}}' }, 2),
    ],
    edges: [edge('start', 'write'), edge('write', 'finish')],
  };
  const actor = { kind: 'user' };
  const common = { createdAt: now, updatedAt: now, createdBy: actor, graph };
  const save = (record, kind, body) =>
    peer.call('v1/workflows/' + record, { kind, body, events: [], expected: null }, 'PUT');
  await save(definition, 'definition', {
    ...common,
    name,
    description: '',
    updatedBy: actor,
    runsOn: environment,
    elsewhere: false,
  });
  await save(id, 'run', {
    ...common,
    mode: 'static',
    title: name,
    status: 'running',
    startedAt: now,
    driver: { preferred: environment, elsewhere: false },
    definition: { id: definition, name, revision: 1 },
    trigger: { nodeId: 'start', kind: 'manual' },
    inputs: {},
    activations: [
      { id: randomUUID(), revision: 1, nodeId: 'start', status: 'queued', createdAt: now },
    ],
  });
  const result = await until(async () => {
    const doc = (await peer.call('v1/workflows/read', { ids: [id], events: { [id]: 0 } })).docs[0]
      .body;
    assert(!['failed', 'cancelled'].includes(doc.status), 'The remote workflow failed.');
    return doc.status === 'completed' && doc;
  }, 'the remote workflow driver');
  assert.deepEqual(
    result.activations.map((a) => a.nodeId),
    ['start', 'write', 'finish'],
  );
  assert.equal(result.output, 'Note: Codex answer');
  const ref = result.activations[1].output.ref;
  assert.equal(disk(ref.conversationId).messages[1].id, ref.messageId);
  await until(
    async () => (await read(ref.conversationId))?.messages[1]?.id === ref.messageId,
    'the workflow conversation',
  );
  assert.equal(calls(), 4);
}

try {
  const probe = await start({ AGENT_STUDIO_SERVER: '', AGENT_STUDIO_RELAY_URL: '' }, [
    '--server-check',
  ]).result;
  assert.equal(probe.code, 0);
  assert.equal(probe.stdout.trim(), 'agent-studio-server 1');
  assert.equal(probe.stderr, '');
  assert.equal(relay.counts.size, 0);
  assert(!existsSync(join(profile, 'installation.json')));
  if (!gpui) {
    assert.equal(
      (await start({ AGENT_STUDIO_SERVER: '0' }, ['--server-check-typo']).result).code,
      2,
    );
  }
  await fail({ AGENT_STUDIO_RELAY_URL: '' });
  await fail({ CREDENTIALS_DIRECTORY: '' });
  await fail({ AGENT_STUDIO_RELAY_URL: 'https://invalid.invalid' });
  await fail({ AGENT_STUDIO_RELAY_KEY_FILE: join(area, 'outside-fixture') });
  await fail({ STUDIO_GPUI_VERIFY_INSTALLED: 'codex' });
  assert(!existsSync(join(profile, 'installation.json')));
  const first = start();
  await until(() => relay.counts.get('GET /v1/state/revision'), 'a rejected key attempt');
  assert(!relay.counts.get('POST /v1/heartbeat'));
  assert(!relay.counts.get('POST /v1/state/patch'));
  writeFileSync(key, relay.key + '\n');
  await until(() => relay.counts.get('POST /v1/heartbeat'), 'retry after key rotation');
  const install = json(join(profile, 'installation.json'));
  assert.equal(install.name, env.AGENT_STUDIO_COMPUTER_NAME);
  const metadata = await until(async () => {
    const { meta } = await peer.call('v1/state/meta');
    return meta?.fleet?.connections?.length && meta;
  }, 'the local CLI inventory');
  const account = metadata.fleet.accounts.find((a) => a.provider === 'codex');
  const connection = metadata.fleet.connections.find(
    (c) => c.accountId === account.id && c.environmentId === install.id,
  );
  const presence = await until(async () => {
    const item = await online(install.id);
    return (
      item?.connections.some(
        (c) => c.connectionId === connection.id && c.auth === 'ready' && c.installed,
      ) && item
    );
  }, 'a ready local account');
  assert(presence.features.includes('signIn') && presence.queues && presence.repositories);
  assert.equal(presence.start, undefined);
  await fail({});
  console.log(
    'Configuration isolation, rejected key, key-file retry, server identity and exclusive writer passed.',
  );
  const chat = await exercise(install.id, connection.id);
  console.log('Remote run, typed stream, durable checkpoint, stale request and wrong host passed.');
  await accountChanges(install.id, connection);
  const writeFailure = join(cli, 'fail-save_workspace_patch');
  writeFileSync(writeFailure, '', { flag: 'wx' });
  await queue(chat);
  assert(!existsSync(writeFailure));
  console.log('Queue from another computer sent once and acknowledged.');
  await interruption(install.id, chat.settings);
  console.log('Transient outage, reconnect and explicit cancellation passed.');
  await workflow(install.id, connection.id);
  console.log('Static workflow acquired its own lease and saved its agent reply.');
  const model = await unavailableRenderer(install.id, chat.settings);
  assert.equal(calls(), 5);
  console.log('A retained model on a server without Chromium reports unsupported views.');
  await first.stop();
  const binding = readFileSync(join(profile, 'relay-workspace.json'), 'utf8');
  checkNoSecrets(binding);
  await relay.replacement(true);
  relay.counts.clear();
  const replaced = start({
    AGENT_STUDIO_RELAY_KEY_FILE: key,
    CREDENTIALS_DIRECTORY: join(files, 'unused'),
  });
  await until(() => relay.counts.get('GET /v1/state/revision'), 'replacement binding validation');
  await sleep(1000);
  assert(!relay.counts.get('POST /v1/state/patch'));
  assert(!relay.counts.get('POST /v1/heartbeat'));
  assert.equal(readFileSync(join(profile, 'relay-workspace.json'), 'utf8'), binding);
  await replaced.stop();
  await relay.replacement(false);
  relay.counts.clear();
  const reopened = start({
    AGENT_STUDIO_RELAY_KEY_FILE: key,
    AGENT_STUDIO_COMPUTER_NAME: 'Ignore second name',
  });
  await until(() => relay.counts.get('POST /v1/heartbeat'), 'restored original server');
  assert.equal(json(join(profile, 'installation.json')).name, env.AGENT_STUDIO_COMPUTER_NAME);
  assert.equal((await read(chat.id)).messages.at(-1).status, 'complete');
  // Losing the helper after a real commit must cause the supervisor to
  // return failure, so a manager can restart it instead of keeping a
  // disconnected process alive. Never kill a process by name or pid.
  const update = await read(chat.id);
  update.title = 'Durable after helper interruption';
  update.updatedAt = new Date().toISOString();
  const lost = join(cli, 'lose-save_workspace_patch');
  writeFileSync(lost, '', { flag: 'wx' });
  await patch([update]);
  await until(() => !existsSync(lost), 'a committed edit without its acknowledgement');
  await until(() => reopened.app.exitCode !== null, 'a nonzero supervisor exit');
  assert.equal((await reopened.result).code, 1);
  assert.equal(disk(chat.id).title, update.title);
  relay.counts.clear();
  const restored = start({ STUDIO_GPUI_RENDERER: renderer });
  await until(
    () => relay.counts.get('POST /v1/heartbeat'),
    'a clean start after helper interruption',
  );
  assert.equal((await read(chat.id)).title, update.title);
  const views = renderer ? await modelPictures(install.id, model) : undefined;
  await restored.stop();
  if (renderer) {
    assert(!readdirSync(join(profile, 'tmp')).some((file) => file.startsWith('model-')));
    relay.counts.clear();
    const cache = start();
    await until(() => relay.counts.get('POST /v1/heartbeat'), 'cached model host');
    const second = await modelPictures(install.id, model);
    assert.deepEqual(second, views);
    await cache.stop();
    console.log(
      'Eight 1600px model pictures rendered, stored and served again without a renderer.',
    );
  }
  assert.equal(calls(), 5, 'A restored service cannot dispatch the completed turn again.');
  await automaticTurns(install.id, connection.id);
  await sequentialComparisons(install.id, connection);
  for (const name of readdirSync(profile, { recursive: true }).filter(
    (file) => file.endsWith('.json') || file.endsWith('.jsonl'),
  )) {
    checkNoSecrets(readFileSync(join(profile, name), 'utf8'));
  }
  console.log('Replacement rejection, identity restoration and no duplicate turn passed.');
} finally {
  for (const proc of children) {
    if (proc.exitCode === null) {
      const end = once(proc, 'close');
      proc.stdin.end('stop\n');
      await end;
    }
  }
  await relay.close();
  assert.equal(dirname(area), realpathSync(parent));
  rmSync(area, { recursive: true, force: true, maxRetries: 5 });
}
