import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';

async function held(gate) {
  const deadline = Date.now() + 10000;
  while (!gate.pending) {
    assert(Date.now() < deadline, 'Expected the login request on the loopback relay');
    await pause(20);
  }
}

export async function signIns({
  server,
  page,
  sibling,
  login,
  call,
  keys,
  host,
  status,
  connection,
}) {
  const active = randomUUID();
  const during = randomUUID();
  const view = (method, ...args) => call(page, method, ...args);
  const start = (id) => view('start_login', id, host.environment, connection);
  const refresh = () => host.call('v1/heartbeat', status);
  const route = (id) => 'POST /v1/jobs/' + id + '/cancel';
  const read = (id) => host.call('v1/jobs/' + id);
  const stop = (id) => host.call('v1/jobs/' + id + '/cancel', {});
  const cleared = async () => {
    assert.equal(await login(page), 'SignedOut');
    assert.deepEqual(await keys(page), []);
  };
  const begin = () => page.waitForFunction(() => !window.view.connected());

  // A second login is already on the wire when the user signs out. Retire
  // the UI at once, but wait for both submissions before deleting the cookie.
  await refresh();
  await start(active);
  const [claimed] = await host.call('v1/jobs');
  assert.equal(claimed.id, active);
  const before = server.counts.get('DELETE /v1/browser-session');
  const submit = server.pauseLogin(true, 'submit');
  const pending = assert.rejects(start(during), /SignedOut/);
  let logout;
  try {
    await held(submit);
    logout = view('disconnect');
    await begin();
    assert.equal(server.counts.get('DELETE /v1/browser-session'), before);
  } finally {
    submit.release();
  }
  await Promise.all([pending, logout]);
  for (const id of [active, during]) {
    assert.equal(server.counts.get(route(id)), 1);
    assert.equal((await read(id)).cancel, true);
  }
  assert.equal((await read(during)).status, 'cancelled');
  await cleared();

  // Resolve a lost submit by original id. If a pending Cancel is accepted but
  // loses its response during logout, read the same job, never submit twice.
  assert.equal(await login(page, server.key), 'ready');
  const uncertain = randomUUID();
  await refresh();
  server.fault = 'lose-login';
  await assert.rejects(start(uncertain), /Http\(503\)/);
  const stopping = randomUUID();
  await start(stopping);
  const owned = await host.call('v1/jobs');
  assert.deepEqual(owned.map((job) => job.id).sort(), [uncertain, stopping].sort());
  const cancel = server.pauseLogin(true, 'cancel', stopping);
  server.fault = 'lose-cancel';
  const stopped = assert.rejects(view('cancel', stopping), /SignedOut/);
  try {
    await held(cancel);
    logout = view('disconnect');
    await begin();
  } finally {
    cancel.release();
  }
  await Promise.all([logout, stopped]);
  for (const id of [uncertain, stopping]) {
    assert.equal(server.counts.get(route(id)), 1);
    assert.equal((await read(id)).cancel, true);
  }
  await cleared();

  // A rejected cleanup must not keep a signed-in browser session or cache.
  assert.equal(await login(page, server.key), 'ready');
  const denied = randomUUID();
  await refresh();
  await start(denied);
  server.fault = 'reject-cancel';
  await assert.rejects(view('disconnect'), /StopSignIn/);
  await cleared();
  assert.equal((await read(denied)).cancel, false);
  await stop(denied);

  // The newer session can have exactly the same origin, device and workspace.
  // A response arriving after that transition may neither cancel nor log it out.
  assert.equal(await login(page, server.key), 'ready');
  const old = randomUUID();
  await refresh();
  await start(old);
  const deletes = server.counts.get('DELETE /v1/browser-session');
  const guard = server.pauseLogin(true, 'read', old);
  try {
    logout = view('disconnect');
    await held(guard);
    assert.equal(await login(sibling), 'SignedOut');
    assert.equal(await login(sibling, server.key), 'ready');
    await call(sibling, 'set_pref', 'after', 'survives');
  } finally {
    guard.release();
  }
  await logout;
  assert.equal(server.counts.get('DELETE /v1/browser-session'), deletes);
  assert(!server.counts.has(route(old)));
  assert.equal((await read(old)).cancel, false);
  await stop(old);
  assert.equal(await call(sibling, 'get_pref', 'after'), 'survives');
  assert.equal(await login(page), 'ready');
  await view('disconnect');
  await cleared();
}
