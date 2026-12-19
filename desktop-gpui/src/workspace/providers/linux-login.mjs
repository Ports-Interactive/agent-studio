// Distribution approval is exercised with discovery stubs only. The normal
// fixture host rejects a WSL command even with this locally approved login.
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { list } from '../../../qa/accounts.mjs';

export async function distributionLogin(driver, host, wsl, first) {
  const choose = list(driver);
  const { until, press, profile, saved, shot } = driver;
  const idle = (s) =>
    s.page === 'Connections' &&
    !s.panel &&
    !s.accounts.saving &&
    !s.saving &&
    !s.inventory.checking;
  const ledger = join(profile, 'terminal-logins.json');
  const grants = () => (existsSync(ledger) ? JSON.parse(readFileSync(ledger, 'utf8')) : {});
  const stored = () =>
    saved().meta.fleet.connections.find((c) => c.environmentId === wsl.id && c.terminalLogin);
  assert.deepEqual(grants(), {});
  assert(!stored());
  await choose('add-Codex-' + wsl.id);
  await until(
    (s) => s.panel && s.controls['link-' + first.accountId] && s.controls['use-terminal-login'],
    'Use a Linux login only by choice',
  );
  await press('link-' + first.accountId);
  await until(
    (s) => s.panel && !s.controls['account-name'] && s.controls['use-terminal-login'],
    'Select an existing account',
  );
  await press('use-terminal-login');
  await until(
    (s) => s.controls['allow-terminal-signin'] && s.controls['allow-terminal-tools'],
    'Linux login permissions',
  );
  await shot('inventory-approve');
  await press('add-account');
  await until(
    (s) => idle(s) && s.accounts.count === 7 && stored() && grants()[stored().id],
    'Save local Linux approval',
  );
  const next = stored();
  assert.equal(next.accountId, first.accountId);
  assert.equal(next.sharedContext, 'none');
  assert(!Object.hasOwn(next, 'permissions'));
  const record = grants()[next.id];
  assert.equal(record.environment, host.id);
  assert.deepEqual(record.distribution, [wsl.id, wsl.distribution]);
  assert.deepEqual(record.permissions, { accountChanges: false, extensionChanges: false });
  const codex = driver
    .state()
    .inventory.managed.find((m) => m.id === wsl.id)
    .providers.find((p) => p.id === 'codex');
  assert.equal(codex.borrowed, 1, 'Only the other account may borrow');
  await choose('manage-' + next.id);
  await until(
    (s) => s.panel && s.controls['allow-terminal-tools'],
    'Manage the explicitly approved distribution',
  );
  await press('use-terminal-login');
  await until((s) => s.panel && !s.controls['allow-terminal-tools'], 'Uncheck Linux login');
  await press('save-panel');
  await until(
    (s) => idle(s) && s.accounts.count === 7 && !grants()[next.id],
    'Revoke without removing the connection',
  );
  assert.equal(stored().id, next.id);
  await choose('manage-' + next.id);
  await until(
    (s) => s.panel && s.controls['use-terminal-login'] && !s.controls['allow-terminal-tools'],
    'Permission stays revoked',
  );
  await press('disconnect-' + next.id);
  await press('remove-connection');
  await until((s) => idle(s) && s.accounts.count === 6 && !stored(), 'Remove the Linux connection');
  assert.deepEqual(grants(), {});
  console.log('Separate distribution login permission, local-only scope and revocation passed');
}
