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
}
