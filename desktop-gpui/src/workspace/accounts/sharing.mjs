// Disposable Windows profile. The synthetic host always uses the dry
// permission path. No prompt, elevated process or real account is involved.
import assert from 'node:assert/strict';
import {
  lstatSync,
  realpathSync,
  existsSync,
  readFileSync,
  writeFileSync,
  readdirSync,
  mkdirSync,
} from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { list } from '../../../qa/accounts.mjs';

const selected = (fleet, provider) => {
  const owner = fleet.accounts.find(
    (a) => a.name === (provider === 'claude' ? 'Claude QA' : 'Codex secondary'),
  );
  return fleet.connections.find((c) => c.accountId === owner.id);
};
const source = (root, provider) => join(root, 'home', '.' + provider);
const profile = (root, provider, id) => join(root, 'profiles', provider, id);
const folder = (provider) => (provider === 'claude' ? 'plugins' : 'skills');
const settings = (provider) => (provider === 'claude' ? 'settings.json' : 'config.toml');
const sample = (provider) =>
  provider === 'claude' ? '{"cleanupPeriodDays":321,"fixture":"shared"}' : 'fixture = "shared"';

export function stage(root) {
  const file = join(root, 'workspace.json');
  assert.equal(realpathSync(file), file);
  assert(lstatSync(file).isFile() && lstatSync(file).nlink === 1);
  assert(lstatSync(join(root, '.studio-qa')).isFile());
  assert(
    !['.studio-native', '.studio-installed-clis', '.studio-service'].some((name) =>
      existsSync(join(root, name)),
    ),
  );
  const data = JSON.parse(readFileSync(file, 'utf8'));
  assert.equal(data.version, 4);
  assert.equal(data.chats.length, 0);
  for (const provider of ['codex', 'claude']) {
    const c = selected(data.rest.fleet, provider);
    assert.equal(c.profile, 'isolated');
    assert.equal(c.sharedContext, 'none');
    delete c.sharedContext;
    const home = source(root, provider);
    assert.equal(realpathSync(home), home);
    mkdirSync(join(home, folder(provider)), { recursive: true });
    writeFileSync(join(home, folder(provider), 'fixture.txt'), 'Shared skills only', {
      flag: 'wx',
    });
    writeFileSync(join(home, settings(provider)), sample(provider), { flag: 'wx' });
  }
  writeFileSync(file, JSON.stringify(data));
}

function verify(root, provider, id) {
  const home = source(root, provider);
  const own = profile(root, provider, id);
  const directory = join(own, folder(provider));
  assert(lstatSync(directory).isSymbolicLink());
  assert.equal(realpathSync(directory), realpathSync(join(home, folder(provider))));
  assert.equal(readFileSync(join(directory, 'fixture.txt'), 'utf8'), 'Shared skills only');
  assert.equal(readFileSync(join(home, settings(provider)), 'utf8'), sample(provider));
  assert.equal(
    readdirSync(join(root, 'tmp')).filter((n) => n.startsWith('.context-links-')).length,
    0,
  );
}

export async function exercise(driver) {
  const { press, shot, saved, until, profile: root } = driver;
  const choose = list(driver);
  const bound = await boundClaude(driver);
  await press('connections');
  await until((s) => s.page === 'Connections' && !s.inventory.checking, 'Check managed profiles');
  for (const provider of ['codex', 'claude']) {
    const { id } = selected(saved().meta.fleet, provider);
    const local = join(profile(root, provider, id), settings(provider));
    verify(root, provider, id);
    if (existsSync(local) && lstatSync(local).isSymbolicLink()) {
      assert.equal(
        realpathSync(local),
        realpathSync(join(source(root, provider), settings(provider))),
      );
      console.log(provider, 'linked with existing OS permission');
      continue;
    }
    await choose('allow-links-' + id);
    await until(
      (s) => s.controls['sharing-error-' + id] && s.controls['allow-links-' + id],
      'Keep the retry after declining Windows permission',
    );
    await pause(200);
    await shot('links-' + provider);
    verify(root, provider, id);
    assert(!existsSync(local));
    console.log(provider, 'folder links and Windows dry-run declined');
  }
  await freshTransition(driver, bound);
}

async function boundClaude(driver) {
  const { saved, press, until, send, profile: root } = driver;
  const { id } = selected(saved().meta.fleet, 'claude');
  await press('location-2');
  await press('agent-' + id);
  await until((s) => s.provider === 'claude' && !s.panel && s.models, 'Choose managed Claude');
  await send('Check private session continuity');
  await until(
    (s) => s.outcome === 'complete' && !s.saving && !s.running,
    'Bind a local Claude session',
  );
  const chat = saved().chats[0];
  assert.equal(chat.settings.connectionId, id);
  assert.match(chat.id, /^[a-f0-9-]{36}$/);
  const path = join(root, 'native-sessions', chat.id + '.json');
  assert.equal(realpathSync(path), path);
  const record = JSON.parse(readFileSync(path, 'utf8'));
  assert.equal(record.version, 2);
  assert.equal(record.received, true);
  assert.match(record.id, /^[a-f0-9-]{36}$/);
  const projects = join(source(root, 'claude'), 'projects');
  assert.equal(realpathSync(projects), projects);
  const directory = join(projects, 'fixture-owned');
  mkdirSync(directory);
  const privateFile = join(
    profile(root, 'claude', id),
    'projects',
    'fixture-owned',
    record.id + '.jsonl',
  );
  const file = join(directory, record.id + '.jsonl');
  const text =
    JSON.stringify({
      sessionId: record.id,
      type: 'assistant',
      message: { content: 'synthetic bound conversation' },
    }) + '\n';
  writeFileSync(file, text + '{', { flag: 'wx' });
  assert.equal(realpathSync(privateFile), file);
  return { privateFile, file, text };
}

async function freshTransition(driver, bound) {
  const { saved, press, shot, input, until, profile: root } = driver;
  const choose = list(driver);
  const current = (provider) => selected(saved().meta.fleet, provider);
  const open = async (provider, keys) => {
    const state = await until(
      (s) => !s.inventory.checking && !s.contexts?.visible,
      'Wait for managed account',
    );
    if (state.panel) {
      await press('close-panel');
      await until((s) => !s.panel && !s.inventory.checking, 'Close the previous account');
    }
    await choose('manage-' + current(provider).id);
    await press('shared-context');
    await until(
      (s) => s.contexts?.shared && !s.contexts.saving,
      'Open context source for ' + provider,
    );
    await press('context-source-0');
    for (const key of keys) await input(key);
    await input('enter');
    await until((s) => s.contexts.changed, 'Choose shared context source for ' + provider);
    await press('context-save');
  };
  const committed = async (provider, choice) => {
    await until(
      (s) =>
        !s.contexts.visible &&
        !s.saving &&
        !s.inventory.checking &&
        (current(provider).sharedContextConnectionId ||
          current(provider).sharedContext ||
          'computer') === choice,
      'Save managed ' + provider + ' context',
    );
  };
  await open('claude', ['down']);
  await until(
    (s) => s.contexts.error && !s.contexts.saving && s.contexts.visible,
    'Block the incomplete transcript',
  );
  await shot('links-incomplete');
  assert.equal(current('claude').sharedContext, undefined);
  assert.equal(realpathSync(bound.privateFile), bound.file);
  assert.equal(readFileSync(bound.file, 'utf8'), bound.text + '{');
  writeFileSync(bound.file, bound.text);
  await press('context-save');
  await committed('claude', 'none');
  await until(
    () => existsSync(bound.privateFile) && realpathSync(bound.privateFile) === bound.privateFile,
    'Restore only the bound session',
  );
  assert.equal(readFileSync(bound.privateFile, 'utf8'), bound.text);
  assert.equal(readFileSync(bound.file, 'utf8'), bound.text);
  writeFileSync(bound.privateFile, bound.text + bound.text);
  await open('claude', ['up']);
  await until(
    (s) => s.contexts.error && !s.contexts.saving && s.contexts.visible,
    'Keep a newer private transcript',
  );
  assert.equal(current('claude').sharedContext, 'none');
  assert.equal(readFileSync(bound.privateFile, 'utf8'), bound.text + bound.text);
  assert.equal(readFileSync(bound.file, 'utf8'), bound.text);
  await shot('links-different');
  await input('escape');
  await until((s) => !s.contexts.visible, 'Return to managed profiles');
  const account = saved().meta.fleet.accounts.find((a) => a.name === 'Codex QA').id;
  const connection = saved().meta.fleet.connections.find((c) => c.accountId === account);
  await open('codex', ['down', 'down']);
  await committed('codex', connection.id);
  const linked = join(profile(root, 'codex', current('codex').id), 'skills');
  await until(
    () => !existsSync(linked) || !lstatSync(linked).isSymbolicLink(),
    'Remove only authorized account links',
  );
  await open('codex', ['up']);
  await committed('codex', 'none');
  if ((await driver.state()).panel) {
    await press('close-panel');
    await until((s) => !s.panel, 'Close account settings');
  }
  await choose('exit-connections');
  await until((s) => s.page === 'Chats' && !s.panel && !s.saving, 'Return to the local chat');
  assert.equal(
    readFileSync(join(source(root, 'codex'), 'skills', 'fixture.txt'), 'utf8'),
    'Shared skills only',
  );
  assert.equal(readFileSync(bound.file, 'utf8'), bound.text);
  console.log(
    'Verified managed session restore, rejected incomplete and stale copies, selected and removed an account source',
  );
}
