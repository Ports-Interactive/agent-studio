// Exercise the real Connections controls and CLI pipes. Fixtures must set
// HOME to this synthetic directory before their instrumentation can run.
import assert from 'node:assert/strict';
import {
  readFileSync,
  writeFileSync,
  lstatSync,
  realpathSync,
  existsSync,
  mkdirSync,
} from 'node:fs';
import { join } from 'node:path';
import { list } from '../../../qa/accounts.mjs';

const home = (profile) => join(profile, 'terminal-test-home');
const file = (profile) => join(profile, 'terminal-logins.json');
const permissions = (profile) => JSON.parse(readFileSync(file(profile), 'utf8'));
const original = 'Terminal file kept intact.';
const placeholder = (profile) => join(home(profile), '.codex', 'AGENTS.md');

export function stage(profile) {
  assert.equal(realpathSync(profile), profile);
  assert(lstatSync(join(profile, '.studio-qa')).isFile());
  assert(
    !existsSync(join(profile, '.studio-native')) &&
      !existsSync(join(profile, '.studio-installed-clis')),
  );
  assert(!existsSync(file(profile)));
  if (process.argv.includes('--disconnected-drafts')) {
    const cli = join(profile, '..', 'cli');
    assert.equal(realpathSync(cli), cli);
    writeFileSync(join(cli, '.studio-recovery'), '', { flag: 'wx' });
  }
  const target = home(profile);
  mkdirSync(target);
  for (const folder of ['.codex', '.claude', '.gemini']) mkdirSync(join(target, folder));
  writeFileSync(placeholder(profile), original, { flag: 'wx' });
}

export function expected(profile) {
  return existsSync(file(profile)) ? 4 + Object.keys(permissions(profile)).length : 4;
}

export async function exercise(driver) {
  const { press, shot, profile, start, shutdown, saved, send, until, type } = driver;
  const choose = list(driver);
  const ready = (s) => !s.panel && !s.saving && !s.accounts.saving;
  const first = saved().meta.fleet;
  assert.equal(first.connections.length, 4);
  assert(!existsSync(join(home(profile), 'fixture.jsonl')));
  await press('connections');
  await choose('add-Codex');
  const draft = await until(
    (s) => s.panel && s.controls['account-name'] && s.controls['use-terminal-login'],
    'Local terminal choice',
  );
  assert(!draft.controls['allow-terminal-signin'] && !draft.controls['allow-terminal-tools']);
  await type('Synthetic terminal');
  await press('use-terminal-login');
  await until(
    (s) => s.controls['allow-terminal-signin'] && s.controls['allow-terminal-tools'],
    'Explicit permissions',
  );
  await shot('terminal-new');
  await press('add-account');
  const active = await until(
    (s) => ready(s) && s.accounts.count === 5 && s.available === 5,
    'Authorize existing login without starting sign-in',
  );
  assert.equal(active.login.pending, 0);
  const row = saved().meta.fleet.connections.find((c) => c.terminalLogin === true);
  assert(row && row.profile === 'isolated' && row.sharedContext === 'none');
  const missing = (key) => Object.hasOwn(row, key) === false;
  for (const key of ['permissions', 'accountChanges', 'extensionChanges', 'path', 'home'])
    assert(missing(key));
  const current = () => permissions(profile)[row.id];
  assert.deepEqual(current().permissions, { accountChanges: false, extensionChanges: false });
  await choose('manage-' + row.id);
  await until((s) => s.controls['allow-terminal-signin'], 'Manage permissions');
  await press('allow-terminal-signin');
  await press('save-panel');
  await until(
    (s) => ready(s) && s.available === 5 && current()?.permissions.accountChanges,
    'Save sign-in choice',
  );
  await shutdown();
  await start();
  assert.deepEqual(current().permissions, { accountChanges: true, extensionChanges: false });
  await press('connections');
  await choose('manage-' + row.id);
  await until((s) => s.controls['allow-terminal-signin'], 'Local approval survives a restart');
  await press('allow-terminal-signin');
  await press('allow-terminal-tools');
  await shot('terminal-allow');
  await press('save-panel');
  await until(
    (s) => ready(s) && s.available === 5 && current()?.permissions.extensionChanges,
    'Save extension choice',
  );
  assert.deepEqual(current().permissions, { accountChanges: false, extensionChanges: true });
  await choose('chat-' + row.id);
  await until((s) => s.page === 'Chats' && !s.panel, 'New conversation with the terminal account');
  const liveDraft =
    process.argv.includes('--revoked-draft') && !process.argv.includes('--transfer');
  await send(liveDraft ? 'CLI TEST MESSAGE 1 [usage-live]' : 'CLI TEST MESSAGE 1');
  await until(
    (s) => !s.running && s.messages >= 2 && s.outcome === 'complete' && !s.saving,
    'A real CLI protocol turn in the mock terminal home',
  );
  const chat = saved().chats[0];
  assert.equal(chat.settings.connectionId, row.id);
  const logs = readFileSync(join(home(profile), '.codex', 'fixture.jsonl'), 'utf8')
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line));
  assert(logs.some((r) => r.method === 'turn/start'));
  if (process.argv.includes('--transfer')) {
    await (await import('./transfer.mjs')).exercise(driver, row, first);
  }
  const pending =
    process.argv.includes('--revoked-draft') &&
    (await (await import('./revoked.mjs')).holdTerminalDraft(driver, choose, row));
  await press('connections');
  await choose('manage-' + row.id);
  await until((s) => s.controls['allow-terminal-tools'], 'Reopen existing settings');
  if (liveDraft) {
    await until(
      (s) => s.usage.live && s.usage.available,
      'Capture a live reading on the terminal login',
    );
    await press('allow-terminal-tools');
    await press('save-panel');
    await until(
      (s) => ready(s) && s.available === 5 && current()?.permissions.extensionChanges === false,
      'Revoke extension changes only',
    );
    const refreshed = await until(
      (s) => s.usage.live && s.usage.available && !s.usage.checking,
      'Keep the same account reading after a permission edit',
    );
    assert.equal(refreshed.balance.selected, row.id);
    await choose('manage-' + row.id);
    await until(
      (s) => s.controls['allow-terminal-tools'],
      'Reopen before revoking the entire login',
    );
  }
  await press('use-terminal-login');
  await until(
    (s) => s.panel && s.controls['use-terminal-login'] && !s.controls['allow-terminal-signin'],
    'Disable the outside login',
  );
  await shot('terminal-revoke');
  await press('save-panel');
  await until(
    (s) => ready(s) && s.available === 4 && !current() && !s.controls['chat-' + row.id],
    'Revoke approval, keep the saved connection',
  );
  if (pending) await pending.revoked();
  if (process.argv.includes('--transfer')) {
    await (await import('./transfer.mjs')).afterRevocation(driver, choose);
  }
  await choose('manage-' + row.id);
  await until(
    (s) => s.controls['use-terminal-login'] && !s.controls['allow-terminal-signin'],
    'No permissions after revocation',
  );
  await press('use-terminal-login');
  await until((s) => s.panel && s.controls['allow-terminal-signin'], 'Explicitly connect again');
  await press('save-panel');
  await until((s) => ready(s) && s.available === 5 && current(), 'Restore explicitly');
  assert.deepEqual(current().permissions, { accountChanges: false, extensionChanges: false });
  if (pending) await pending.restored();
  if (process.argv.includes('--transfer')) {
    await (await import('./transfer.mjs')).afterRestore(driver, choose, row);
  }
  await choose('manage-' + row.id);
  await press('disconnect-' + row.id);
  await press('remove-connection');
  await until(
    (s) => ready(s) && s.available === 4 && s.accounts.count === 4,
    'Remove the connection and permission',
  );
  if (process.argv.includes('--missing')) {
    await (await import('./recovery.mjs')).exercise(driver, choose);
  }
  assert.deepEqual(permissions(profile), {});
  assert.deepEqual(saved().meta.fleet.connections, first.connections);
  assert.equal(readFileSync(placeholder(profile), 'utf8'), original);
  if (process.argv.includes('--disconnected-drafts')) {
    await (await import('./disconnected.mjs')).exercise(driver, choose);
  }
  console.log(
    'Windows private defaults, permission grant, restart, turn, revocation, reconnect and disconnect passed',
  );
}
