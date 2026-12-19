// A fresh GPUI installation and a disposable 1.x relay. No production
// address, provider login, user profile or system credential service.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';

const workspaces = 'v1/workspace-admin/workspaces';

async function eventually(read, description) {
  const deadline = Date.now() + 20000;
  while (!(await read())) {
    assert(Date.now() < deadline, description);
    await pause(80);
  }
}

export async function desktopLifecycle({ relay, press, saved, shot, raw, until }) {
  const { call } = testDevice(relay);
  const chat = saved().chats[0];
  assert(chat?.messages.length >= 2);
  const containsChat = async () => (await call('v1/state/manifest')).chats[chat.id];
  const installation = await call('v1/state/revision');
  await eventually(containsChat, 'Desktop published its local conversation');
  await press('connections');
  const connected = () =>
    until(
      (s) => s.relay === 'Connected' && !s.panel && s.sync.synced && !s.sync.error,
      'Desktop synchronized',
    );
  await connected();
  const detached = () =>
    until(
      (s) => s.relay === 'Disconnected' && s.ready && !s.panel && s.controls['relay-configure'],
      'Detached desktop retains local workspace',
    );
  const attempt = async (key, success) => {
    await press('relay-configure');
    const before = await until((s) => s.panel && s.controls['relay-key'], 'Show desktop pairing fields');
    const prior = relay.counts.get('GET /v1/state/revision') ?? 0;
    await raw(relay.origin);
    await press('relay-key');
    await raw(key);
    await press('pair');
    if (success) return connected();
    await until(
      (s) =>
        s.sync.pairField !== before.sync.pairField &&
        relay.counts.get('GET /v1/state/revision') > prior &&
        s.relay === 'Disconnected' &&
        s.panel &&
        s.controls.pair,
      'Reject another workspace on a bound installation',
    );
    await press('relay-cancel');
    await detached();
    assert(saved().chats.some((c) => c.id === chat.id && c.title === chat.title));
  };

  await relay.replacement(true);
  try {
    await detached();
    assert.notEqual((await call('v1/state/revision')).instanceId, installation.instanceId);
    await shot('desktop-replacement');
    await attempt(relay.key, false);
    const fresh = await call('v1/state/manifest');
    assert.deepEqual(fresh.chats, {});
    assert.deepEqual((await call('v1/state/meta')).meta.fleet.connections, []);
  } finally {
    await relay.replacement(false);
  }
  assert.equal((await call('v1/state/revision')).instanceId, installation.instanceId);
  const second = await call(workspaces, { name: 'Separate desktop workspace', role: 'member' });
  await attempt(second.token, false);
  const member = testDevice(relay, undefined, second.token);
  assert.deepEqual((await member.call('v1/state/manifest')).chats, {});
  await attempt(relay.key, true);

  // A delayed poll must never remount a retired session after a disconnect.
  const { meta, revision } = await call('v1/state/meta');
  meta.codexInstructions = 'Arrived after disconnect';
  const held = relay.pauseMetadata(false);
  try {
    await call('v1/state/patch', { revision, meta });
    await until(() => held.pending, 'Delay one poll while disconnecting');
    await press('relay-configure');
    await press('sign-out');
    await until(
      (s) => s.relay === 'SigningOut' && !s.panel,
      'Disconnect while the request is pending',
    );
  } finally {
    held.release();
  }
  await detached();
  assert.notEqual(saved().meta.codexInstructions, meta.codexInstructions);
  await attempt(relay.key, true);
  await until(
    (s) => !s.saving && saved().meta.codexInstructions === meta.codexInstructions,
    'Fetch the remote change on explicit reconnect',
  );
  assert(await containsChat());
  await press('exit-connections');
  await until((s) => s.page === 'Chats' && s.chats > 0, 'Return to desktop after reconnection');
  console.log(
    'desktop passed server replacement, private binding, disconnect during poll and reconnect',
  );
}

async function cachedRows(page) {
  return page.evaluate(async () => {
    const database = await new Promise((resolve, reject) => {
      const request = indexedDB.open('studio-gpui.relay', 1);
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
    try {
      return await new Promise((resolve, reject) => {
        const tx = database.transaction('workspace', 'readonly');
        const request = tx.objectStore('workspace').count();
        tx.oncomplete = () => resolve(request.result);
        tx.onabort = () => reject(tx.error);
      });
    } finally {
      database.close();
    }
  });
}

export async function viewerLifecycle({
  relay,
  page,
  name,
  press,
  shot,
  until,
  login,
  type,
  saved,
}) {
  const { call } = testDevice(relay);
  const workspace = await call(workspaces, { name: 'Private ' + name, role: 'member' });
  const path = workspaces + '/' + workspace.workspace.id;
  const member = testDevice(relay, undefined, workspace.token);
  const stamp = new Date().toISOString();
  const chat = {
    id: randomUUID(),
    title: 'Only for this workspace',
    createdAt: stamp,
    updatedAt: stamp,
    settings: { provider: 'codex', model: 'fixture', reasoning: 'medium', instructions: '' },
    messages: [
      {
        id: randomUUID(),
        role: 'assistant',
        status: 'complete',
        createdAt: stamp,
        blocks: [{ type: 'markdown', text: 'Private conversation' }],
      },
    ],
  };
  await member.call('v1/state/patch', { revision: 0, upsert: [chat] });
  const owner = saved().chats[0];
  assert(owner?.messages.length >= 2);
  const openPanel = async () => {
    await press('open-nav');
    await press('connections');
    await press('relay-configure');
    await until((s) => s.panel && s.controls['sign-out'], 'Open current workspace settings');
  };
  const signInGate = async () => {
    const state = await until(
      (s) => !s.ready && s.relay === 'Disconnected' && s.controls.pair,
      'Return to sign-in after session retirement',
    );
    assert.equal(state.chats, 0);
    assert.equal(state.messages, 0);
    assert.equal(state.draft, 0);
    assert(!state.panel && !state.drawer && !state.controls.submit && !state.controls['open-nav']);
    assert(state.controls.install);
    await eventually(
      async () => (await cachedRows(page)) === 0,
      'Clear detached browser workspace cache',
    );
  };
  const memberView = async () => {
    await until(
      (s) => s.ready && s.relay === 'Connected' && s.chats === 1 && !s.available,
      'Private workspace without owner accounts',
    );
    await press('open-nav');
    const state = await until(
      (s) => s.drawer && s.controls['open-' + chat.id],
      'Only the member conversation is listed',
    );
    assert(!state.controls['open-' + owner.id]);
    await press('open-' + chat.id);
    await until((s) => !s.drawer && s.messages === 1, 'Open private conversation');
  };

  await openPanel();
  await press('sign-out');
  await signInGate();
  await login(workspace.token);
  await memberView();
  await type('Private draft ' + name);
  await until((s) => s.draft && !s.saving, 'Keep member draft locally');
  assert((await cachedRows(page)) > 0);
  const peer = await page.context().newPage();
  try {
    await peer.goto(relay.origin + '/?qa=1');
    await peer.waitForFunction(() => window.studioFrame?.ready && window.studioFrame.chats === 1);
    await page.bringToFront();
    await openPanel();
    const next = await call(path + '/rotate', {});
    await signInGate();
    await shot('revoked');
    await peer.bringToFront();
    await peer.waitForFunction(() => {
      const frame = window.studioFrame;
      return (
        frame?.relay === 'Disconnected' &&
        !frame.ready &&
        !frame.chats &&
        !frame.draft &&
        !frame.panel
      );
    });
    await peer.close();
    await page.bringToFront();
    await page.reload();
    await signInGate();
    const rejected = page.waitForResponse(
      (r) =>
        r.url() === relay.origin + '/v1/browser-session' &&
        r.request().method() === 'POST' &&
        r.status() === 401,
    );
    await login(workspace.token);
    await rejected;
    await signInGate();
    await login(next.token);
    await memberView();
  } finally {
    if (!peer.isClosed()) await peer.close();
  }

  await call(path + '/disable', {});
  await signInGate();
  await login(relay.key);
  await until(
    (s) => s.ready && s.available === 4 && s.chats === saved().chats.length,
    'Restore owner after disabling member',
  );
  // Reopen the same 1.x data directory and verify automatic restoration
  // from the existing session without another pairing POST. This also gives
  // the next browser engine an independent server process.
  const paired = relay.counts.get('POST /v1/browser-session');
  await relay.restart();
  await page.reload();
  await until(
    (s) => s.ready && s.available === 4 && s.chats === saved().chats.length,
    'Remember the owner session through a real relay restart',
    45000,
  );
  assert.equal(relay.counts.get('POST /v1/browser-session'), paired);
  await press('open-nav');
  const restored = await until(
    (s) => s.drawer && s.controls['open-' + owner.id],
    'Owner data restored',
  );
  assert(!restored.controls['open-' + chat.id]);
  assert.equal(restored.draft, 0);
  await press('open-' + owner.id);
  await until(
    (s) => !s.drawer && s.messages === owner.messages.length,
    'Owner conversation intact',
  );
  await openPanel();
  relay.offline = true;
  try {
    await press('sign-out');
    await signInGate();
  } finally {
    relay.offline = false;
  }
  await page.reload();
  await signInGate();
  console.log(
    name,
    'passed workspace isolation, two-tab rotation, disabled member, owner restore, relay restart and offline sign-out',
  );
}
