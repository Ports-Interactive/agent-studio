// Private loopback only. The native host invokes the bundled CLI test programs.
// Never write sign-in payloads, authorization pages or codes to the test log.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { until } from './desktop.mjs';
import { leaseProbe } from '../../relay-client/tests/leases.mjs';

export async function remoteActions({
  server,
  user,
  peer,
  submit,
  terminal,
  write,
  confirm,
  starter,
}) {
  const { environment, connection } = peer;
  const { revision, meta } = await user.call('v1/state/meta');
  const fleet = meta.fleet;
  const foreign = randomUUID();
  const other = randomUUID();
  fleet.computers.push({ id: other, name: 'Second machine' });
  fleet.environments.push({ id: foreign, name: 'Second', computerId: other, platform: 'linux' });
  function add(environmentId, name) {
    const accountId = randomUUID();
    const id = randomUUID();
    fleet.accounts.push({ id: accountId, name, purpose: 'work', provider: 'claude' });
    fleet.connections.push({
      id,
      accountId,
      environmentId,
      profile: 'isolated',
      sharedContext: 'none',
    });
    return id;
  }
  const first = add(environment, 'Synthetic first');
  const second = add(environment, 'Synthetic second');
  const away = add(foreign, 'Elsewhere');
  await user.call('v1/state/patch', { revision, meta });
  assert.equal(await confirm(), true);

  const start = async (method, args) => {
    const id = randomUUID();
    await submit(id, method, args);
    return id;
  };
  const complete = async (method, args, expected = 'complete') => {
    const id = await start(method, args);
    const job = await terminal(id);
    assert.equal(job.method, method);
    assert.equal(job.source, user.environment);
    assert.equal(job.target, environment);
    assert.equal(job.status, expected, method + ' outcome');
    if (method.startsWith('signIn') || method.startsWith('toolOutput')) {
      // The relay removes sensitive reads after the requester has received the result.
      await assert.rejects(user.call('v1/jobs/' + id), /\(404\)/);
    }
    return job;
  };
  const ask = async (method, args) => (await complete(method, args)).result;
  const denied = async (method, args) => {
    const job = await complete(method, args, 'error');
    assert(job.error && job.result == null, method + ' refused');
    assert.equal(job.events.length, 0, 'Rejected requests cannot see another account');
    return job.error;
  };

  // Neither a different host nor a different connection on this host can
  // complete or replace a pending authentication request.
  const begin = async (connectionId) => {
    const job = await start('signIn', { provider: 'claude', connectionId });
    const view = await until(async () => {
      const state = await user.call('v1/jobs/' + job);
      assert.notEqual(state.status, 'error', 'Synthetic Claude sign-in started');
      return state.events.at(-1);
    }, 'waiting sign-in');
    assert(view.phase === 'waiting' && view.id && view.connectionId === connectionId);
    assert(view.code && view.codeExpected);
    assert(new URL(view.url).hostname === 'login.example.invalid');
    return { job, id: view.id };
  };
  const codeFor = (id, connectionId = first) => ({ id, connectionId, code: 'test#test-state' });
  assert.match(
    await denied('signIn', { provider: 'claude', connectionId: away }),
    /another computer/,
  );
  const waiting = await begin(first);
  const sibling = await begin(second);
  assert.notEqual(sibling.id, waiting.id);
  assert.match(await denied('signInCode', codeFor(waiting.id, second)), /sign-in has ended/);
  assert.match(await denied('signInCode', codeFor(waiting.id, away)), /another computer/);
  assert.equal((await user.call('v1/jobs/' + waiting.job)).status, 'running');
  await user.call('v1/jobs/' + waiting.job + '/cancel', {});
  const stopped = await terminal(waiting.job);
  assert(stopped.cancel && stopped.result.phase === 'cancelled');
  assert(stopped.result.connectionId === first && !stopped.result.url && !stopped.result.userCode);
  await assert.rejects(user.call('v1/jobs/' + waiting.job), /\(404\)/);
  const live = await user.call('v1/jobs/' + sibling.job);
  assert(live.status === 'running' && !live.cancel && live.events.at(-1).id === sibling.id);
  await ask('signInCode', codeFor(sibling.id, second));
  const separate = await terminal(sibling.job);
  assert(!separate.cancel && separate.result.id === sibling.id);
  assert(separate.result.phase === 'connected' && separate.result.connectionId === second);
  const renewed = await begin(first);
  assert.notEqual(renewed.id, waiting.id);
  assert.match(await denied('signInCode', codeFor(waiting.id)), /sign-in has ended/);
  const checking = await ask('signInCode', codeFor(renewed.id));
  assert(checking.id === renewed.id && checking.connectionId === first);
  const connected = await terminal(renewed.job);
  assert(connected.result.phase === 'connected' && connected.result.id === renewed.id);
  assert(!connected.result.url && !connected.result.userCode);
  assert.equal(connected.events.length, 1);
  assert(connected.events[0].phase === 'connected' && !connected.events[0].url);
  const codex = { provider: 'codex', connectionId: connection };
  const fast = await ask('signIn', codex);
  assert(fast.connectionId === connection && fast.phase === 'connected' && !fast.userCode);
  assert(!JSON.stringify((await user.call('v1/state/meta')).meta).includes('test#test-state'));

  // Discovery, context and folders must use the precise connection or environment.
  const [models, context, folders] = await Promise.all([
    ask('models', codex),
    ask('context', {
      ...codex,
      model: 'fixture',
      conversationId: randomUUID(),
      location: null,
      forked: false,
    }),
    ask('folders', { environmentId: environment, path: '' }),
  ]);
  assert(models.codex.some((m) => m.id === 'fixture'));
  assert.equal(context.provider, 'codex');
  assert.equal(context.instructionLimit, 65536);
  assert(folders.entries.some((e) => e.name === 'Projects' && e.repository));
  assert(!folders.entries.some((e) => e.name === 'private.txt'));
  assert.match(await denied('folders', { environmentId: foreign, path: '' }), /another computer/);
  const project = folders.entries.find((e) => e.name === 'Projects');
  const child = await ask('folders', { environmentId: environment, path: project.path });
  assert.equal(child.parent, folders.path);

  // Materialize a fresh remote reply through the real provider protocol.
  const text = '[files]';
  const runId = randomUUID(),
    conversationId = randomUUID(),
    assistantId = randomUUID();
  const createdAt = new Date().toISOString();
  const agent = starter.settings;
  const messages = [
    {
      id: randomUUID(),
      role: 'user',
      createdAt,
      status: 'complete',
      blocks: [{ type: 'markdown', text }],
    },
    {
      id: assistantId,
      role: 'assistant',
      createdAt,
      settings: agent,
      runId,
      status: 'running',
      blocks: [],
    },
  ];
  await write([{ ...starter, id: conversationId, title: 'Files over the relay', messages }]);
  assert.equal(await confirm(), true);
  await submit(runId, 'run', {
    connectionId: connection,
    request: { runId, conversationId, assistantId, agent, messages: [{ role: 'user', text }] },
  });
  await peer.wait('follow', (e) => e.id === runId);
  const done = await peer.wait('finished', (e) => e.id === runId);
  assert.equal(done.error, null);
  const completed = await terminal(runId);
  const sent = completed.events.find((e) => e.kind === 'sentfiles')?.sentFiles;
  assert(sent && sent.runId === runId && sent.files.length === 4 && sent.toolId);
  assert(sent.files.every((file) => !file.path && !/[\\/]/.test(file.name)));
  const ref = (i) => ({
    runId,
    toolId: sent.toolId,
    connectionId: connection,
    index: sent.files[i].index,
  });
  const [photo, document, rows, raw, model] = await Promise.all([
    ask('toolOutputImage', ref(0)),
    ask('toolOutputDocument', ref(1)),
    ask('toolOutputTable', { ...ref(2), sheet: 0, start: 1, count: 2 }),
    ask('toolOutputFile', ref(2)),
    ask('toolOutputModel', ref(3)),
  ]);
  assert.equal(photo.mediaType, 'image/png');
  assert.equal(Buffer.from(photo.data, 'base64').readUInt32BE(0), 0x89504e47);
  assert.equal(document.text, '# Places\n\nOne **city**\n\n* Recife\n* Lisboa\n');
  assert.equal(document.complete, true);
  assert.deepEqual(rows.rows, [
    ['Recife', 'Brasil'],
    ['Lisboa', 'Portugal'],
  ]);
  assert.equal(
    Buffer.from(raw.data, 'base64').toString(),
    'City,Country\nRecife,Brasil\nLisboa,Portugal\n',
  );
  assert.equal(model.format, 'obj');
  assert.match(Buffer.from(model.data, 'base64').toString(), /^o Sail\n/);
  assert.match(
    await denied('toolOutputFile', { ...ref(2), connectionId: away }),
    /another computer/,
  );
  await denied('toolOutputFile', { ...ref(2), runId: randomUUID() });
  await ask('release', { connectionId: connection, conversationId, closed: true });
  await write([], [conversationId]);
  assert.equal(await confirm(), true);
  const count = async () => {
    peer.send({ op: 'pending-logins' });
    return (await peer.wait('login-count')).count;
  };
  const lease = leaseProbe(server, user, environment);
  // Hold the job's next PUT while only the independent heartbeat is
  // allowed through. The cancellation must reach this same helper once.
  const held = await begin(first);
  assert.equal(await count(), 1);
  await lease.renew(held.job, async () => {
    assert.equal(await count(), 1);
    await user.call('v1/jobs/' + held.job + '/cancel', {});
  });
  const cancelled = await terminal(held.job);
  assert(cancelled.cancel && cancelled.result.phase === 'cancelled');
  await lease.released(held.job);
  assert.equal(await count(), 0);

  // A destructively claimed job whose response vanished was never
  // delivered locally. It must expire without a second invocation.
  const vanished = await lease.lostClaim(() =>
    start('signIn', { provider: 'claude', connectionId: first }),
  );
  const expired = await terminal(vanished);
  assert(expired.status === 'error' && expired.error.includes('expired'));
  assert.equal(await count(), 0);
  await lease.released(vanished);
  assert.equal(server.counts.has('PUT /v1/jobs/' + vanished), false);

  // A real, already waiting helper must stop if the server loses the
  // job. No code can reach that abandoned login after reconnection.
  const old = await begin(second);
  const paused = await lease.pauseUpdate(old.job);
  try {
    assert.equal(await count(), 1);
    server.advance(46000);
    const gone = await terminal(old.job);
    assert(gone.status === 'error' && gone.error.includes('expired'));
  } finally {
    paused.release();
  }
  await lease.released(old.job);
  await until(async () => (await count()) === 0, 'expired sign-in released');
  assert.match(await denied('signInCode', codeFor(old.id, second)), /sign-in has ended/);
  console.log('Passed stalled transfer, heartbeat leases, lost claim and expired remote sign-in.');
  console.log(
    'Passed remote sign-in cancellation, pending connection guards, model and context discovery, folder routing and recorded file reads.',
  );
}
