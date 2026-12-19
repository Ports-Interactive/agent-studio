// Use only a new marked host, without its own network or installer. The host's
// production eligibility guard and the QA marker guard are independent.
import assert from 'node:assert/strict';
import { existsSync, lstatSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';

const selector = cli => join(cli, '.studio-cli-updates');

export function stage(profile, cli) {
  for (const path of [profile, cli]) {
    assert(lstatSync(path).isDirectory());
    assert.equal(realpathSync(path), path);
  }
  assert(lstatSync(join(profile, '.studio-qa')).isFile());
  assert(!existsSync(join(profile, '.studio-native')) && !existsSync(join(profile, '.studio-installed-clis')));
  assert(!existsSync(join(profile, 'cli-updates.json')) && !existsSync(join(profile, 'updates.json')));
  writeFileSync(selector(cli), 'failed', { flag: 'wx' });
}

export async function reveal(driver, key, offset = .45) {
  const { input, until } = driver;
  const start = Date.now();
  let last;
  for (;;) {
    const s = await until(s => s.controls[key], 'Find ' + key);
    const [x, y, w, h] = s.controls[key];
    const delta = y + h / 2 - offset * s.height;
    assert(x >= 0 && x + w <= s.width + 1);
    if ((Math.abs(delta) < 40 || y === last) && y > 48 && y + h < s.height) return;
    assert(Date.now() - start < 16000, 'Scroll to ' + key + ' at ' + y);
    input('wheel', 678, 410, -120 * Math.sign(delta) * Math.max(1, Math.round(Math.abs(delta) / 66)));
    last = y;
    await pause(350);
  }
}

export async function journey(driver) {
  const { profile, cli, press, until, shot, start, shutdown } = driver;
  const file = join(profile, 'cli-updates.json');
  const saved = () => JSON.parse(readFileSync(file, 'utf8'));
  const status = s => s.inventory.updates;
  const done = s => !status(s).reading && !status(s).busy && !status(s).error;
  const open = async () => {
    await press('settings');
    await until(s => s.page === 'Settings' && done(s) && status(s).revision > 0, 'Load local CLI update options');
    await reveal(driver, 'cli-automatic-codex');
  };
  const automatic = { claude: true, codex: true, gemini: true };
  await open();
  const initial = status(await until(s => s.controls['check-cli-updates'], 'Enable manual check'));
  assert.deepEqual(initial.automatic, automatic);
  assert(initial.notice);
  assert.deepEqual(initial.statuses, []);
  assert(!existsSync(file));
  for (const provider of ['claude', 'codex', 'gemini', 'claude', 'gemini']) {
    const id = 'cli-automatic-' + provider;
    await reveal(driver, id);
    await press(id);
    automatic[provider] = !automatic[provider];
    await until(s => done(s) && status(s).automatic[provider] === automatic[provider], 'Save '+provider);
    assert.deepEqual(saved(), automatic);
  }
  await shot('cli-settings');
  const check = async phase => {
    await reveal(driver,'check-cli-updates');
    await press('check-cli-updates');
    const after = await until(s => done(s) && status(s).statuses.length===3 &&
      status(s).statuses.every(v => v.phase === ({ claude:'current', codex:phase, gemini:'managed' })[v.provider]) &&
      s.controls['check-cli-updates'] && s.available===4 && s.models>0, 'Resolve '+phase+' and refresh catalogs');
    await reveal(driver, 'check-cli-updates', .8);
    await shot('cli-'+phase);
    return status(after);
  };
  const failed = await check('failed');
  assert.equal(failed.refreshed,0);
  assert(lstatSync(selector(cli)).isFile() && realpathSync(selector(cli)) === selector(cli));
  writeFileSync(selector(cli), 'updated');
  const updated = await check('updated');
  assert.equal(updated.refreshed, 2);
  assert(updated.revision >= failed.revision + 6);
  await press('connections');
  await until(s => s.page==='Connections' && done(s) && !s.inventory.checking && status(s).refreshed===2,
    'Keep the reported catalog after duplicate readings');
  await shot('cli-versions');
  await shutdown();
  await start();
  await open();
  const reopened = status(await until(s => done(s), 'Read updated settings'));
  assert.deepEqual(reopened.automatic, automatic);
  assert.deepEqual(reopened.statuses,[]);
  assert.deepEqual(saved(),automatic);
  assert(!existsSync(join(profile, 'updates.json')));
  console.log('CLI status stream, failed check, both matching model refreshes, restart and isolation passed');
}
