// Exercise both sides of the real 1.x job protocol with an isolated desktop.
// Run from cargo test --test relay_host, which supplies the fixture binary.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { fixture, testDevice } from '../../relay-client/tests/fixture.mjs';
import { desktop, until } from './desktop.mjs';
import { remoteActions } from './remote-actions.mjs';

const server = await fixture();
let peer;
try {
  peer = await desktop(server, process.argv[2]);
  const user = testDevice(server);
  const { environment, connection, seed } = peer;
  const access = async (expected, op = 'admin') => {
    peer.send({ op });
    assert.equal((await peer.wait('admin')).verdict, expected);
  };
  await access('visible');
  server.fault = 'no-administration';
  await access('hidden');
  server.fault = 'administration-unavailable';
  await access('unavailable');
  server.fault = 'normal';
  const confirm = async () => {
    peer.send({ op: 'confirm' });
    return (await peer.wait('confirmed')).ok;
  };
  await until(async () => (await user.call('v1/state/manifest')).chats[seed], 'desktop seed');
  const { meta } = await user.call('v1/state/meta');
  assert.equal(meta.fleet.connections[0].id, connection);
  const read = async (id) => (await user.call('v1/state/chats', { ids: [id] })).chats[0];
  const write = async (upsert = [], remove = []) => {
    const { revision } = await user.call('v1/state/revision');
    await user.call('v1/state/patch', { revision, upsert, remove });
    peer.send({ op: 'flush' });
  };
  const starter = await read(seed);
  assert.equal(starter.title, 'Test from desktop');
  assert.equal(starter.messages[0].blocks[0].type, 'activity');
  await until(
    async () => (await peer.read(seed)).baseline?.title === starter.title,
    'first checkpoint',
  );
  const incoming = {
    ...starter,
    id: randomUUID(),
    title: 'Shared with a second computer',
    messages: [],
  };
  await write([incoming]);
  assert.equal(await confirm(), true);
  assert.equal((await peer.read(incoming.id)).baseline.title, incoming.title);
  const delta = await peer.wait('changes', (e) => e.upsert.includes(incoming.id));
  assert.ok(delta.changesId > 0);
  await until(async () => {
    const data = await peer.read(incoming.id);
    return data.saved?.id === incoming.id && data.baseline?.id === incoming.id;
  }, 'durable copy before checkpoint');
  peer.send({ op: 'hydrate', chat: incoming.id });
  assert.equal((await peer.wait('full')).title, incoming.title);
  peer.send({ op: 'hydrate', chat: randomUUID() });
  assert.ok((await peer.wait('failed')).message);

  const draft = 'chat:' + incoming.id;
  peer.send({ op: 'draft', key: draft, text: 'One\nTwo' });
  assert.equal(await confirm(), true);
  assert.equal((await user.call('v1/drafts/read', { since: 0 })).drafts[0].text, 'One\nTwo');
  peer.send({ op: 'flush' });
  const receipt = await peer.wait('changes', (e) => e.drafts.some((d) => d.key === draft));
  assert.equal(receipt.drafts[0].shared, receipt.drafts[0].updatedAt);
  const saved = await user.call('v1/drafts/read', { since: 0 });
  assert.equal(saved.drafts[0].text, 'One\nTwo');
  await user.call('v1/drafts/write', {
    since: saved.revision,
    drafts: [
      {
        key: draft,
        base: saved.drafts[0].updatedAt,
        updatedAt: saved.drafts[0].updatedAt + 1,
        cleared: true,
      },
    ],
  });
  peer.send({ op: 'flush' });
  assert.equal(
    (await peer.wait('changes', (e) => e.drafts.some((d) => d.cleared))).drafts[0].key,
    draft,
  );

  const run = randomUUID();
  const agent = incoming.settings;
  const question = {
    id: randomUUID(),
    role: 'user',
    createdAt: new Date().toISOString(),
    status: 'complete',
    blocks: [{ type: 'markdown', text: 'CLI TEST MESSAGE 1' }],
  };
  const reply = {
    id: randomUUID(),
    role: 'assistant',
    runId: run,
    status: 'running',
    settings: agent,
    createdAt: new Date().toISOString(),
    blocks: [],
  };
  await write([{ ...incoming, messages: [question, reply] }]);
  const request = {
    agent,
    runId: run,
    conversationId: incoming.id,
    assistantId: reply.id,
    messages: [{ role: 'user', text: 'CLI TEST MESSAGE 1' }],
  };
  const submit = (id, method, args) =>
    user.call('v1/jobs', {
      id,
      target: environment,
      source: user.environment,
      method,
      args,
    });
  await submit(run, 'run', { request, connectionId: connection });
  assert.equal((await peer.wait('follow')).id, run);
  assert.equal((await peer.wait('event', (e) => e.event === 'text')).id, run);
  const finished = await peer.wait('finished');
  assert.equal(finished.error, null);
  assert.equal(finished.answer, 'Codex answer');
  const terminal = async (id) =>
    until(async () => {
      const state = await user.call('v1/jobs/' + id);
      return ['complete', 'error', 'cancelled'].includes(state.status) && state;
    }, 'terminal job');
  const job = await terminal(run);
  assert.equal(job.status, 'complete');
  assert.ok(job.events.some((e) => e.kind === 'text' && e.text === 'Codex answer'));
  await until(
    async () => (await read(incoming.id))?.messages.at(-1)?.status === 'complete',
    'remote reply checkpoint',
  );
  const stored = await peer.read(incoming.id);
  assert.equal(stored.saved.messages.at(-1).blocks.at(-1).text, 'Codex answer');
  const invalid = randomUUID();
  await submit(invalid, 'run', {
    request: { ...request, runId: invalid },
    connectionId: connection,
  });
  assert.equal((await terminal(invalid)).status, 'error', 'stale run rejected');
  const wrong = randomUUID();
  await submit(wrong, 'models', { connectionId: randomUUID(), provider: 'codex' });
  assert.equal((await terminal(wrong)).status, 'error', 'wrong host rejected');
  const release = randomUUID();
  await submit(release, 'release', {
    connectionId: connection,
    conversationId: incoming.id,
    closed: true,
  });
  assert.equal((await terminal(release)).status, 'complete');
  await write([], [incoming.id]);
  await peer.wait('changes', (e) => e.remove.includes(incoming.id));
  await until(async () => {
    const files = await peer.read(incoming.id);
    return files.saved === null && files.baseline === null;
  }, 'durable removal');
  server.offline = true;
  assert.equal(await confirm(), false);
  peer.send({ op: 'flush' });
  await peer.wait('phase', (e) => e.value === 'Reconnecting');
  server.offline = false;
  assert.equal(await confirm(), true);
  peer.send({ op: 'flush' });
  await peer.wait('phase', (e) => e.value === 'Connected');
  await access('retired', 'admin-logout');
  await peer.wait('phase', (e) => e.value === 'Disconnected');
  await access('retired');
  assert.equal(await confirm(), false);
  server.counts.clear();
  peer.pair();
  await peer.wait('ready');
  await access('visible');
  peer.send({ op: 'hydrate', chat: seed });
  await peer.wait('full');
  await until(() => server.counts.get('POST /v1/drafts/read'), 'first draft refresh');
  assert.equal(server.counts.get('POST /v1/state/chats'), undefined);
  assert.equal(server.counts.get('GET /v1/state'), undefined);
  peer.send({ op: 'resolve', expected: 'conflict' });
  await peer.wait('not-resolved');
  assert.equal(await confirm(), true);
  // A polled instruction change precedes a save the editor composed against
  // the previous projection. Each device edits a different provider.
  const before = await user.call('v1/state/meta');
  before.meta.codexInstructions = 'Remote instructions';
  await user.call('v1/state/patch', { revision: before.revision, meta: before.meta });
  assert.equal(await confirm(), true);
  peer.send({ op: 'instructions' });
  assert.equal(await confirm(), true);
  const combined = (await user.call('v1/state/meta')).meta;
  assert.equal(combined.codexInstructions, 'Remote instructions');
  assert.equal(combined.claudeInstructions, 'Local instructions');
  server.fault = 'hold-sync';
  peer.send({ op: 'alter' });
  assert.equal(await confirm(), false);
  await peer.wait('sync', (s) => s.error && !s.fleet);
  const current = await user.call('v1/state/meta');
  current.meta.fleet.accounts[0].name = 'Remote edit';
  await user.call('v1/state/patch', { revision: current.revision, meta: current.meta });
  server.fault = 'normal';
  peer.send({ op: 'flush' });
  await peer.wait('sync', (s) => s.fleet && s.error);
  peer.send({ op: 'resolve', expected: 'saved' });
  await peer.wait('resolved');
  assert.equal(await confirm(), true);
  const after = (await user.call('v1/state/meta')).meta;
  assert.equal(after.fleet.accounts[0].name, 'Remote edit');
  assert.equal(after.codexInstructions, 'Remote instructions');
  assert.equal(after.claudeInstructions, 'Local instructions');
  const phaseAfter = (sequence, value) =>
    peer.wait('phase', (event) => event.sequence > sequence && event.value === value);
  let checkpoint = peer.cursor();
  peer.send({ op: 'restore' });
  await peer.wait('ready');
  await phaseAfter(checkpoint, 'Connected');
  assert.equal(await confirm(), true);
  server.offline = true;
  checkpoint = peer.cursor();
  peer.send({ op: 'restore' });
  await phaseAfter(checkpoint, 'Restoring');
  await phaseAfter(checkpoint, 'Reconnecting');
  server.offline = false;
  await peer.wait('ready');
  await phaseAfter(checkpoint, 'Connected');
  // Hold the automatic retry in flight. The actor receives its answer only
  // after the UI has retired that generation and queued an explicit logout.
  const admitted = peer.readyCount();
  checkpoint = peer.cursor();
  server.fault = 'unavailable-session';
  peer.send({ op: 'restore' });
  await phaseAfter(checkpoint, 'Reconnecting');
  const recheck = server.pauseMetadata(false, 'revision');
  server.fault = 'normal';
  try {
    await until(() => recheck.pending, 'deferred session recheck');
    peer.send({ op: 'cancel-restore' });
    await peer.wait('retired');
    await access('retired');
  } finally {
    recheck.release();
  }
  await phaseAfter(checkpoint, 'Disconnected');
  assert.equal(peer.readyCount(), admitted, 'a stale retry did not open a session');
  await access('retired');
  checkpoint = peer.cursor();
  peer.send({ op: 'restore' });
  await phaseAfter(checkpoint, 'Disconnected');
  assert.equal(peer.readyCount(), admitted, 'the explicit disconnect removed the pairing');
  checkpoint = peer.cursor();
  peer.pair();
  await peer.wait('ready');
  await phaseAfter(checkpoint, 'Connected');
  assert.equal(peer.readyCount(), admitted + 1);
  await access('visible');
  await remoteActions({ server, user, peer, submit, terminal, write, confirm, starter });
  checkpoint = peer.cursor();
  peer.send({ op: 'logout' });
  await phaseAfter(checkpoint, 'Disconnected');
  checkpoint = peer.cursor();
  peer.send({ op: 'restore' });
  await phaseAfter(checkpoint, 'Disconnected');
  await access('retired');
  console.log(
    'Passed native bridge with 1.x relay, GPUI host, isolated Codex fixture, disk sync, draft receipts, job checks, restart and outage.',
  );
} finally {
  try {
    await peer?.close();
  } finally {
    await server.close();
  }
}
