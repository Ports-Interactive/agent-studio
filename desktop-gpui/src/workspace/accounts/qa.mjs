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
  const second = fleet.accounts.find((a) => a.name === 'Codex secondary');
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
  fleet.connections.push({
    id: randomUUID(),
    accountId: second.id,
    environmentId: environment,
    profile: 'isolated',
    sharedContext: 'none',
  });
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
  else assert(!screen.controls['manage-computer'], 'The Viewer must not claim a computer');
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
  await press('add-account');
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
