// Real private Windows controls and paired GPUI Viewer. CLI sign-in and the
// second computer are deterministic fixtures. No login or home is imported.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { lstatSync, readFileSync, realpathSync, writeFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { list } from '../../../qa/accounts.mjs';

export function stageFleet(profile) {
  const index = join(profile, 'workspace.json');
  assert.equal(realpathSync(index), index);
  assert(lstatSync(index).isFile() && lstatSync(index).nlink === 1);
  assert(lstatSync(join(profile, '.studio-qa')).isFile());
  assert(
    !existsSync(join(profile, '.studio-native')) &&
      !existsSync(join(profile, '.studio-installed-clis')),
  );
  const data = JSON.parse(readFileSync(index, 'utf8'));
  const { fleet } = data.rest;
  assert.equal(data.version, 4);
  assert.equal(data.chats.length, 0);
  assert.equal(fleet.connections.length, 4);

  const destination = randomUUID(),
    other = randomUUID(),
    environment = randomUUID();
  fleet.computers.push(
    { id: destination, name: 'Combined machines' },
    { id: other, name: 'Disconnected notebook' },
  );
  fleet.environments.push({
    id: environment,
    name: 'Disconnected computer',
    computerId: other,
    platform: 'linux',
  });
  for (const account of fleet.accounts.filter((a) => a.provider !== 'gemini')) {
    fleet.connections.push({
      id: randomUUID(),
      accountId: account.id,
      environmentId: environment,
      profile: 'isolated',
      sharedContext: 'none',
    });
  }
  for (const caseName of ['native', 'chromium', 'webkit']) {
    fleet.accounts.push({
      id: randomUUID(),
      provider: 'claude',
      name: 'Unlinked ' + caseName,
      purpose: 'personal',
    });
  }
  writeFileSync(index, JSON.stringify(data));
}
async function checkSaved(saved, condition, what) {
  const deadline = Date.now() + 24000;
  do {
    const { meta } = saved();
    if (condition(meta.fleet, meta)) return meta;
    await delay(130);
  } while (Date.now() < deadline);
  throw Error('Not saved on the desktop: ' + what);
}
const active = (f) => f.environments.find((e) => e.platform === 'windows');
const local = (f, account) =>
  f.connections.find((c) => c.environmentId === active(f).id && c.accountId === account.id);
const ready = (s) => !s.panel && !s.saving && !s.accounts.saving;
const desktopOnly = async (driver) => {
  const { press, type, shot, saved, until } = driver;
  const choose = list(driver);
  const before = saved().meta.fleet;
  const source = active(before);
  const destination = before.computers.find((c) => c.name === 'Combined machines');
  assert(source && destination && source.computerId !== destination.id);
  const second = before.accounts.find((a) => a.name === 'Codex secondary');
  const link = local(before, second);
  const remote = before.connections.find((c) => c.id !== link.id && c.accountId === second.id);
  await choose('manage-' + remote.id);
  const blocked = await until(
    (s) => s.panel && s.controls['account-name'],
    'Offline computer account',
  );
  assert(!blocked.controls['disconnect-' + remote.id]);
  await press('keep-account');
  await choose('manage-' + link.id);
  await until((s) => s.controls['rename-everywhere'], 'Same account on two computers');
  await type(' group');
  await press('save-panel');
  await until(ready, 'Save the shared name');
  await checkSaved(
    saved,
    (f) => f.accounts.find((a) => a.id === second.id)?.name.includes('group'),
    'global name',
  );
  await choose('manage-' + link.id);
  await until(
    (s) => s.controls['account-name'],
    'Focus the account before turning off shared rename',
  );
  await type(' local');
  await press('rename-everywhere');
  await press('color-teal');
  await shot('separate');
  await press('save-panel');
  await until(ready, 'Save the local label');
  const { fleet: after, accountColors } = await checkSaved(
    saved,
    (f) => f.connections.find((c) => c.id === link.id)?.accountId !== second.id,
    'split',
  );
  const split = after.connections.find((c) => c.id === link.id);
  assert(split && split.environmentId === source.id);
  assert.equal(after.connections.find((c) => c.id === remote.id).accountId, second.id);
  assert(after.accounts.find((a) => a.id === split.accountId)?.name.includes('local'));
  assert(!after.accounts.find((a) => a.id === second.id).name.includes('local'));
  assert.equal(accountColors.find((c) => c.accountId === split.accountId)?.color, 'teal');

  const move = async (id, rename) => {
    await choose('manage-computer');
    await until((s) => s.panel && s.controls['computer-name'], 'Open computer settings');
    if (rename) await type(' regrouped');
    await press('advanced-group');
    await press('computer-group');
    await press('group-target-' + id);
    await shot(rename ? 'computer' : 'return-computer');
    await press('save-panel');
    await until(ready, 'Regroup the Windows installation');
    const { fleet } = await checkSaved(
      saved,
      (f) => active(f).computerId === id,
      'environment membership',
    );
    assert.equal(active(fleet).id, source.id);
    assert.equal(fleet.connections.find((c) => c.id === link.id).accountId, split.accountId);
    assert(fleet.computers.find((c) => c.id === source.computerId).name.includes('regrouped'));
  };
  await move(destination.id, true);
  await driver.shutdown();
  await driver.start();
  assert.equal(active(saved().meta.fleet).computerId, destination.id);
  await press('connections');
  await move(source.computerId, false);
};

// Change a shared name over the relay, then split the offline installation.
// A new label belongs to the chosen installation. Both connections and the
// account on the online host must keep their original identities.
async function viewerRename(driver) {
  const { name, saved, until, type, press, shot } = driver;
  const choose = list(driver);
  const before = saved().meta;
  const original = before.fleet.accounts.find(
    (a) => a.name === (name === 'chromium' ? 'Codex QA' : 'Claude QA'),
  );
  assert(original);
  const current = local(before.fleet, original);
  const peer = before.fleet.connections.find(
    (c) => c.accountId === original.id && c.id !== current.id,
  );
  assert(peer && peer.environmentId !== current.environmentId);
  const label = (f, id) => f.accounts.find((a) => a.id === id);
  const byId = (f, id) => f.connections.find((c) => c.id === id);
  const color = (m, id) => m.accountColors.find((c) => c.accountId === id)?.color;
  const primary = color(before, original.id) === 'green' ? 'pink' : 'green';
  const splitColor = 'orange';
  const edit = async (connection, suffix, tone, shared) => {
    await choose('manage-' + connection.id);
    const opened = await until(
      (s) => s.panel && s.controls['account-name'] && s.controls['rename-everywhere'],
      'Edit shared account from ' + name,
    );
    if (!shared) {
      assert.equal(opened.accounts.color, primary);
      assert(!opened.controls['disconnect-' + peer.id]);
    }
    await type(' ' + suffix);
    if (!shared) await press('rename-everywhere');
    await press('color-' + tone);
    await until((s) => s.accounts.color === tone, 'Select account color');
    await shot(shared ? 'global-account' : 'split-offline-account');
    await press('save-panel');
    await until(ready, 'Save cross-computer account change');
  };
  await edit(current, name, primary, true);
  const together = await checkSaved(
    saved,
    (f, m) => label(f, original.id)?.name.includes(name) && color(m, original.id) === primary,
    'rename shared account across computers',
  );
  assert.equal(together.fleet.accounts.length, before.fleet.accounts.length);
  assert.deepEqual(byId(together.fleet, current.id), current);
  assert.deepEqual(byId(together.fleet, peer.id), peer);

  await edit(peer, 'offline', splitColor, false);
  const updated = await checkSaved(
    saved,
    (f, m) => {
      const next = byId(f, peer.id);
      return (
        next &&
        next.accountId !== original.id &&
        label(f, next.accountId)?.name.includes('offline') &&
        color(m, next.accountId) === splitColor
      );
    },
    'renamed offline login',
  );
  const next = byId(updated.fleet, peer.id);
  assert.equal(updated.fleet.accounts.length, before.fleet.accounts.length + 1);
  assert.equal(updated.fleet.connections.length, before.fleet.connections.length);
  assert(!label(before.fleet, next.accountId));
  assert.deepEqual(next, { ...peer, accountId: next.accountId });
  assert.deepEqual(byId(updated.fleet, current.id), current);
  assert.deepEqual(label(updated.fleet, original.id), label(together.fleet, original.id));
  assert.equal(color(updated, original.id), primary);
  assert.equal(label(updated.fleet, next.accountId).provider, original.provider);
  for (const [connection, expected] of [
    [current, primary],
    [next, splitColor],
  ]) {
    await choose('manage-' + connection.id);
    const shown = await until(
      (s) => s.panel && s.controls['account-name'],
      'Reopen each account after split',
    );
    assert.equal(shown.accounts.color, expected);
    assert(!shown.controls['rename-everywhere']);
    await press('keep-account');
    await until(ready, 'Return to account list');
  }
  console.log(name, 'global and offline-only rename, retained identity, profile and color passed');
}

// Let a real heartbeat reach the Viewer after insertion and before the
// first save acknowledgement. The desktop cannot advertise this ID yet.
// Delay only write completion callbacks in this disposable origin and
// let the transactions themselves commit normally.
async function addDuringHeartbeat({ page, press, until, saved }, label, count) {
  if (!page) return press('add-account');
  await page.evaluate(() => {
    if (location.hostname !== '127.0.0.1') throw Error('Expected disposable relay origin');
    const target = IDBTransaction.prototype;
    const original = Object.getOwnPropertyDescriptor(target, 'oncomplete');
    const held = [];
    let active = true;
    Object.defineProperty(target, 'oncomplete', {
      ...original,
      set(listener) {
        if (
          this.mode !== 'readwrite' ||
          this.db.name !== 'studio-gpui.relay' ||
          typeof listener !== 'function'
        ) {
          return original.set.call(this, listener);
        }
        original.set.call(this, (event) => {
          const deliver = () => listener.call(this, event);
          if (active) held.push(deliver);
          else deliver();
        });
      },
    });
    window.accountReceipt = {
      waiting: () => held.length,
      release() {
        active = false;
        Object.defineProperty(target, 'oncomplete', original);
        for (const deliver of held) deliver();
        delete window.accountReceipt;
      },
    };
  });
  try {
    await press('add-account');
    const pending = (s) => s.accounts.saving && s.accounts.count === count + 1;
    await until(pending, 'Insert the new connection while saving');
    await page.waitForFunction(() => window.accountReceipt?.waiting(), null, { timeout: 5000 });
    // The following request is issued after the first response was
    // decoded, proving the unreported new connection reached the GPUI loop.
    for (let round = 0; round < 2; round++) {
      await page.waitForResponse(
        (r) => new URL(r.url()).pathname.endsWith('/v1/heartbeat') && r.ok(),
        { timeout: 9000 },
      );
    }
    await until(pending, 'Hold the account receipt through the heartbeat');
    assert(!saved().meta.fleet.connections.some((c) => c.accountId === label.id));
  } finally {
    await page.evaluate(() => window.accountReceipt.release());
  }
}

export async function manageFleet(driver) {
  const { press, until, saved, type, shot, name = 'native', page } = driver;
  const choose = list(driver);
  if (page) await press('open-nav');
  await press('connections');
  const screen = await until(
    (s) => s.page === 'Connections' && s.controls['show-detached'],
    'Account labels waiting for a computer',
  );
  if (!page) await desktopOnly(driver);
  else {
    assert(!screen.controls['manage-computer'], 'The Viewer must not claim a computer');
    await viewerRename(driver);
  }
  const begin = saved().meta.fleet;
  const label = begin.accounts.find((a) => a.name === 'Unlinked ' + name);
  assert(label && !begin.connections.some((c) => c.accountId === label.id));
  await choose('show-detached');
  await choose('label-' + label.id);
  await until(
    (s) => s.controls['account-name'] && s.controls['remove-label'],
    'Manage a detached account',
  );
  await type(' restored');
  await press('color-violet');
  await shot('detached');
  await press('save-panel');
  await until(ready, 'Save a detached label');
  const computer = active(begin);
  await checkSaved(
    saved,
    (f, m) =>
      f.accounts.find((a) => a.id === label.id)?.name.includes('restored') &&
      m.accountColors.find((c) => c.accountId === label.id)?.color === 'violet',
    'detached label and color',
  );
  await choose('label-' + label.id);
  await press('connect-' + computer.id);
  const add = await until(
    (s) => s.accounts.linking && s.controls['add-account'],
    'Reuse the detached account',
  );
  if (page) assert(!add.controls['use-terminal-login'], 'The Viewer cannot grant a terminal login');
  await shot('add');
  await addDuringHeartbeat(driver, label, begin.connections.length);
  await until(
    (s) => s.login.phase === 'waiting' && s.controls['cancel-login'],
    'New account sign-in on the selected host',
  );
  const { fleet: connected } = await checkSaved(saved, (f) => local(f, label), 'selected host');
  const added = local(connected, label);
  assert(added && added.profile === 'isolated' && added.environmentId === computer.id);
  assert.equal(connected.connections.filter((c) => c.accountId === label.id).length, 1);
  if (page) {
    await until((s) => s.login.code && s.login.pending === 1, 'Wait for an authorization code');
    await press('login-code');
    await type('test#test-state');
    await press('signin-code');
    await until((s) => !s.panel && !s.login.pending, 'Verify remote sign-in');
  } else {
    await press('cancel-login');
    await until((s) => !s.panel && !s.login.pending, 'Cancel local sign-in');
  }
  await choose('manage-' + added.id);
  await press('disconnect-' + added.id);
  await press('remove-connection');
  await until(ready, 'Leave just the label');
  await checkSaved(saved, (f) => !local(f, label), 'disconnect');
  await choose('label-' + label.id);
  await press('remove-label');
  await until(ready, 'Remove a label without removing any other account');
  const { fleet, accountColors } = await checkSaved(
    saved,
    (f, m) =>
      !f.accounts.some((a) => a.id === label.id) &&
      !m.accountColors.some((a) => a.accountId === label.id),
    'remove orphan and color',
  );
  for (const other of begin.accounts.filter((a) => a.id !== label.id))
    assert.deepEqual(
      fleet.accounts.find((a) => a.id === other.id),
      other,
    );
  assert.equal(accountColors.length, fleet.accounts.length);
  await choose('exit-connections');
  await until((s) => s.page === 'Chats', 'Return from account management');
  console.log(name, 'account label, selected computer, isolated profile and disconnection passed');
}
