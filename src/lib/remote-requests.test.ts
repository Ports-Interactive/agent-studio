// What the phone's page has of what it asked a computer for while the server between them goes away and
// comes back: the page's own transport, over the relay itself, which keeps requests in memory alone.
import { mkdtempSync, rmSync } from 'node:fs';
import type { Server } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createRelay } from '../../relay/server.ts';
import { createChangeMarks } from './change-marks';
import { initialWorkspace, type RunRequest } from './domain';
import { sharedChatSchema, sharedMeta, sharedWorkspace, type RelayJob } from './sync';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
  isTauri: () => false,
  Channel: class {},
}));
vi.mock('./browser-store', () => ({
  browserWorkspaceStore: {
    get: async (keys: string[]) => keys.map(() => undefined),
    snapshot: async (keys: string[]) => ({ values: keys.map(() => undefined), entries: [] }),
    put: async () => true,
    update: async () => {},
  },
}));

const token = 'synthetic-remote-requests-pairing-key';
const ends: (() => Promise<void> | void)[] = [];
beforeEach(() => {
  vi.resetModules();
});
afterEach(async () => {
  for (const end of ends.splice(0).reverse()) await end();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});
const moment = (ms = 50) => new Promise((resolve) => setTimeout(resolve, ms));
async function until<T>(
  what: string,
  look: () => T | undefined | false | Promise<T | undefined | false>,
) {
  for (const began = Date.now(); Date.now() - began < 20_000; await moment()) {
    const found = await look();
    if (found) return found;
  }
  throw new Error(`never ${what}`);
}

/** A phone signed in to the relay, and a computer whose app answers it there. */
async function stands() {
  const directory = mkdtempSync(join(tmpdir(), 'studio-remote-requests-'));
  let relay: Server | undefined;
  const starts = async (port = 0) => {
    relay = createRelay({ token, directory });
    await new Promise<void>((done) => relay!.listen(port, '127.0.0.1', done));
    return (relay.address() as { port: number }).port;
  };
  const port = await starts();
  const origin = `http://127.0.0.1:${port}`;
  const stops = async () => {
    const own = relay;
    relay = undefined;
    own?.closeAllConnections();
    await new Promise((done) => (own ? own.close(done) : done(undefined)));
  };
  ends.push(async () => {
    await stops();
    rmSync(directory, { recursive: true, force: true });
  });
  // The browser: its cookie, and Caddy, which answers 502 with no body while the relay is away.
  const real = globalThis.fetch;
  let cookie = '';
  vi.stubGlobal('navigator', {});
  vi.stubGlobal('window', Object.assign(new EventTarget(), { location: { origin } }));
  vi.stubGlobal('localStorage', {
    getItem: () => null,
    setItem() {},
    removeItem() {},
    key: () => null,
    length: 0,
    clear() {},
  });
  vi.stubGlobal('fetch', async (path: string, options: RequestInit = {}) => {
    if (!relay) return new Response(null, { status: 502 });
    const { credentials: _, keepalive: __, cache: ___, redirect: ____, ...rest } = options;
    const answer = await real(`${origin}${path}`, {
      ...rest,
      headers: { ...(options.headers as object), origin, ...(cookie ? { cookie } : {}) },
    });
    const set = answer.headers.get('set-cookie');
    if (set) cookie = set.split(';')[0];
    return answer;
  });

  const workspace = initialWorkspace();
  const [computer, host, account, connection, chat] = Array.from({ length: 5 }, () =>
    crypto.randomUUID(),
  );
  workspace.fleet.computers.push({ id: computer, name: 'VPS' });
  workspace.fleet.environments.push({
    id: host,
    computerId: computer,
    name: 'Linux',
    platform: 'linux',
  });
  workspace.fleet.accounts.push({ id: account, name: 'Work', provider: 'claude', purpose: 'work' });
  workspace.fleet.connections.push({
    id: connection,
    environmentId: host,
    accountId: account,
    profile: 'existing',
  });
  /** The computer's app, as it speaks with the relay. */
  const speaks = async (method: string, path: string, body?: unknown) => {
    if (!relay) return { status: 502, body: undefined };
    const asks = () =>
      real(`${origin}/v1/${path}`, {
        method,
        headers: {
          authorization: `Bearer ${token}`,
          'x-environment-id': host,
          'x-studio-images': '1',
          'content-type': 'application/json',
        },
        body: body === undefined ? undefined : JSON.stringify(body),
      });
    // A connection kept from before the relay started again ends as it is used.
    const answer = await asks().catch(asks);
    return { status: answer.status, body: await answer.json() };
  };
  const running = new Set<string>();
  const taken: RelayJob[] = [];
  let alive = true;
  let takes = true;
  ends.push(() => void (alive = false));
  const beats = async () => {
    while (alive) {
      const says = { environmentId: host, connections: [], running: [...running] };
      await speaks('POST', 'heartbeat', says).catch(() => {});
      const work = takes ? await speaks('GET', 'jobs').catch(() => undefined) : undefined;
      for (const job of Array.isArray(work?.body) ? (work.body as RelayJob[]) : []) {
        running.add(job.id);
        taken.push(job);
      }
      await moment(100);
    }
  };
  await speaks('POST', 'heartbeat', { environmentId: host, connections: [], running: [] });
  void beats();

  const transport = await import('./transport');
  const marks = createChangeMarks();
  const installation = {
    id: crypto.randomUUID(),
    computerId: crypto.randomUUID(),
    name: 'iPhone',
    platform: 'preview' as const,
  };
  transport.configureRuntime({
    installation,
    workspace: () => workspace,
    shared: () => sharedWorkspace(workspace),
    chat: (id: string) => {
      const found = workspace.conversations.find((c) => c.id === id);
      return found && sharedChatSchema.parse(found);
    },
    chatIds: () => workspace.conversations.map((c) => c.id),
    meta: () => sharedMeta(workspace),
    takeUnsynced: () => marks.takeUnsynced(),
    restoreUnsynced: (changes) => marks.restoreUnsynced(changes),
    applyChats: async () => {},
    fleet: () => workspace.fleet,
    statuses: () => ({}),
    localRuns: () => [],
    apply: async () => {},
    checkpointRun: async () => {},
  });
  await transport.connectRelay(origin, token);
  ends.push(() => transport.disconnectRelay().catch(() => {}));
  const asks = () => {
    const runId = crypto.randomUUID();
    const request = {
      runId,
      agent: {
        provider: 'claude',
        model: 'opus',
        reasoning: 'high',
        instructions: '',
        connectionId: connection,
      },
      messages: [{ role: 'user', text: 'Fix the login' }],
      conversationId: chat,
      assistantId: crypto.randomUUID(),
    } as unknown as RunRequest;
    const said: string[] = [];
    const end = transport.runAgent(request, (event) => {
      if (event.kind === 'text') said.push(event.text ?? '');
    });
    // Looked at once it is over, however long before that it is.
    const over = end.then(
      (how) => ({ how }) as { how?: string; error?: unknown },
      (error) => ({ error }) as { how?: string; error?: unknown },
    );
    let done: { how?: string; error?: unknown } | undefined;
    void over.then((how) => (done = how));
    return { runId, said, over, isOver: () => done };
  };
  return {
    transport,
    connection,
    running,
    taken,
    asks,
    /** The computer's app tells how a request goes. */
    tells: (id: string, body: object) => speaks('PUT', `jobs/${id}`, body),
    stops,
    again: () => starts(port),
    /** Its app takes nothing that is asked from here on. */
    takesNothing: () => (takes = false),
    /** The computer is heard of no more. */
    goes: () => (alive = false),
  };
}
/** A reply that runs on the computer, and shows here. */
async function replies() {
  const stage = await stands();
  const reply = stage.asks();
  const job = await until('taken', () => stage.taken.find((job) => job.id === reply.runId));
  const events = [{ kind: 'text', text: 'Reading the code' }];
  await stage.tells(reply.runId, { status: 'running', events });
  await until('shown', () => reply.said.includes('Reading the code'));
  const { source, method, args } = job;
  /** As the computer's app tells a relay that started again (src-tauri/core/src/devices/jobs.rs). */
  const anew = (text: string) =>
    stage.tells(reply.runId, {
      status: 'running',
      events: [{ kind: 'text', text }],
      request: { source, method, args },
    });
  return { stage, reply, anew };
}

it('goes on with a reply while the server is away and as it comes back without the request', async () => {
  const { stage, reply, anew } = await replies();
  await stage.stops();
  await moment(2_000);
  expect(reply.isOver()).toBeUndefined();
  await stage.again();
  await moment(2_000);
  expect(reply.isOver()).toBeUndefined();
  // Its computer tells of it again, and it shows and stops as before.
  expect((await anew('Changing it')).status).toBe(200);
  await until('shown', () => reply.said.includes('Changing it'));
  await stage.transport.cancelRun(reply.runId, stage.connection);
  const told = await stage.tells(reply.runId, { status: 'running', events: [] });
  expect(told.body.cancel).toBe(true);
  await stage.tells(reply.runId, { status: 'cancelled', events: [], result: 'cancelled' });
  expect(await reply.over).toEqual({ how: 'cancelled' });
}, 30_000);

it('leaves a reply to its chat where the server hears nothing more of it', async () => {
  const { stage, reply } = await replies();
  await stage.stops();
  await stage.again();
  // An earlier release runs there, which only names it: Stop says that it does not come there.
  await expect(stage.transport.cancelRun(reply.runId, stage.connection)).rejects.toThrow(
    'It can only be stopped on the computer that runs it.',
  );
  expect(reply.isOver()).toBeUndefined();
  stage.running.delete(reply.runId);
  const { error } = await reply.over;
  expect(error).toBeInstanceOf(stage.transport.LostRequestError);
  expect(error).toMatchObject({ taken: true });
}, 30_000);

it('ends with why what no computer took, and only then', async () => {
  const stage = await stands();
  stage.takesNothing();
  const reply = stage.asks();
  await moment(1_000);
  await stage.stops();
  await stage.again();
  const { error } = await reply.over;
  expect(error).toMatchObject({
    taken: false,
    message: 'It never reached the other computer. Try again.',
  });
  // One the server did not even get says so, once that stayed away for a while.
  await stage.stops();
  const second = stage.asks();
  expect(await second.over).toMatchObject({ error: { message: 'The server does not answer.' } });
}, 30_000);

it('sends out again a Stop the server forgot before the computer heard of it', async () => {
  const { stage, reply, anew } = await replies();
  await stage.transport.cancelRun(reply.runId, stage.connection);
  await stage.stops();
  await stage.again();
  expect((await anew('Reading the code')).body.cancel).toBe(false);
  await until('stopped', async () => (await anew('Reading the code')).body.cancel);
  await stage.tells(reply.runId, { status: 'cancelled', events: [], result: 'cancelled' });
  expect(await reply.over).toEqual({ how: 'cancelled' });
}, 30_000);

it('gives up a computer the server has not heard for a while, and none for the server itself', async () => {
  const { stage, reply } = await replies();
  await stage.stops();
  vi.useFakeTimers({ toFake: ['Date'] });
  // However long the server is away.
  vi.setSystemTime(Date.now() + 3 * 60 * 60_000);
  await moment(1_500);
  expect(reply.isOver()).toBeUndefined();
  await stage.again();
  await moment(1_500);
  expect(reply.isOver()).toBeUndefined();
  stage.goes();
  await moment(300);
  vi.setSystemTime(Date.now() + 46_000);
  const { error } = await reply.over;
  expect(String(error)).toContain('not been heard of');
}, 30_000);
