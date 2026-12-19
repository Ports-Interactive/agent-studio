// Check that removing a selected account only changes the new-chat
// default. A disconnected draft must never follow an account label.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
import { join } from 'node:path';

export async function exercise(driver, choose) {
  const { press, profile, saved, until, type, shot, start, shutdown, state } = driver;
  assert(existsSync(join(profile, '.studio-qa')));
  const initial = saved().meta.fleet;
  const [first, second] = initial.connections.filter(
    (row) => initial.accounts.find((account) => account.id === row.accountId)?.provider === 'codex',
  );
  const draftPath = join(profile, 'drafts.json');
  const rows = () =>
    existsSync(draftPath) ? JSON.parse(readFileSync(draftPath, 'utf8')).drafts : [];
  const get = (text) => rows().find((r) => r.text === text);
  const remembered = () => saved().meta.preferences.connectionByProvider?.codex;
  const chooseAccount = async (id) => {
    await press('location-2');
    await press('agent-' + id);
    await until(
      (s) => !s.panel && !s.saving && s.balance.selected === id && remembered() === id,
      'Remember the selected account',
    );
  };
  const draft = async (marker, id) => {
    await press('composer-text');
    await type(marker);
    await until(
      (s) =>
        s.draft === marker.length &&
        !s.saving &&
        get(marker)?.scratch?.settings?.connectionId === id,
      'Persist draft with its account',
    );
    return get(marker);
  };
  await choose('chat-' + second.id);
  await until(
    (s) => s.page === 'Chats' && !s.panel && s.composition.scratch,
    'Start with the second local account',
  );
  await chooseAccount(first.id);
  await chooseAccount(second.id);
  const before = await draft('Inactive camera checklist', second.id);
  await press('nav-add');
  await until(
    (s) => !s.draft && s.balance.selected === second.id && !s.panel,
    'Start the second draft',
  );
  await chooseAccount(first.id);
  await chooseAccount(second.id);
  const active = await draft('Hold this draft', second.id);
  const unchanged = () => {
    for (const row of [active, before]) {
      assert.deepEqual(get(row.text)?.scratch, row.scratch);
    }
  };
  await press('connections');
  await choose('manage-' + second.id);
  await press('disconnect-' + second.id);
  await press('remove-connection');
  await until(
    (s) => !s.panel && !s.saving && !s.accounts.saving && s.accounts.count === 3,
    'Finish disconnect',
  );
  assert.equal(
    state().balance.selected,
    second.id,
    'The unsent draft moved to a different account',
  );
  assert.equal(state().draft, active.text.length);
  assert.notEqual(
    remembered(),
    second.id,
    'The new-chat default still names a disconnected profile',
  );
  unchanged();
  await choose('add-Codex');
  await press('link-' + second.accountId);
  await until((s) => s.accounts.linking, 'Reconnect the same account name');
  await press('add-account');
  await until(
    (s) => s.accounts.count === 4 && s.login.phase === 'waiting',
    'Create a new profile under the same label',
  );
  await press('cancel-login');
  await until((s) => !s.panel && !s.saving, 'Finish relinking');
  const replacement = saved().meta.fleet.connections.find((c) => c.accountId === second.accountId);
  assert(replacement && replacement.id !== second.id);
  await choose('exit-connections');
  await until((s) => s.page === 'Chats' && !s.panel && !s.saving, 'Return to the current draft');
  const check = async (row) => {
    const current = await until(
      (s) => s.draft === row.text.length && !s.panel && !s.saving,
      'Open disconnected draft',
    );
    assert.equal(current.balance.selected, second.id);
    assert(!current.balance.following && !current.running);
    assert.equal(current.models, 0);
    assert.equal(current.composition.send, false);
    unchanged();
  };
  await check(active);
  const restore = async (row) => {
    await press('open-' + row.key.slice('scratch:'.length));
    await check(row);
  };
  await restore(before);
  await shot('account-draft-unavailable');
  await press('nav-add');
  await until(
    (s) => !s.draft && s.balance.selected === first.id && s.models > 0 && s.auth === 'ready',
    'Use the original local login for an empty new chat',
  );
  const recent = await draft('Ready to edit', first.id);
  await shutdown();
  // Introduce the same account label on another synthetic computer before
  // reopening. Place it first so a name-only lookup would pick it.
  assert(existsSync(join(profile, '.studio-qa')));
  const index = join(profile, 'workspace.json');
  const data = JSON.parse(readFileSync(index, 'utf8'));
  const computerId = randomUUID();
  const environmentId = randomUUID();
  const remote = randomUUID();
  data.rest.fleet.computers.push({ id: computerId, name: 'Notebook' });
  data.rest.fleet.environments.push({
    id: environmentId,
    computerId,
    name: 'Notebook',
    platform: 'linux',
  });
  data.rest.fleet.connections.unshift({
    id: remote,
    environmentId,
    accountId: second.accountId,
    profile: 'isolated',
  });
  writeFileSync(index, JSON.stringify(data));
  await start();
  await until(
    (s) => s.draft === recent.text.length && s.balance.selected === first.id,
    'Restore the newest connected draft',
  );
  await restore(active);
  await restore(before);
  assert(saved().meta.fleet.connections.some((c) => c.id === remote));
  assert(!existsSync(join(profile, 'profiles', 'codex', remote)));
  assert.equal(state().balance.selected, second.id);
  await chooseAccount(replacement.id);
  await until(
    (s) =>
      s.composition.send &&
      s.auth === 'ready' &&
      !s.saving &&
      get(before.text)?.scratch?.settings?.connectionId === replacement.id,
    'Resume by choosing the new local account explicitly',
  );
  assert.deepEqual(get(active.text)?.scratch, active.scratch);
  assert.deepEqual(get(recent.text)?.scratch, recent.scratch);
  console.log(
    'Disconnected account, preserved drafts, relinked label and fresh-chat fallback passed',
  );
}
