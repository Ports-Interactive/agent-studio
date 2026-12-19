// Hidden GPUI window + phone emulation, disposable profiles only.
import assert from 'node:assert/strict';
import { constants, copyFileSync, existsSync, lstatSync, realpathSync, unlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { scroller } from '../../../qa/scroll.mjs';

const program = 'wsl-fixture.exe';
const failed = (profile) => join(profile, 'tmp', 'wsl-deny');
const installed = (profile) => join(profile, 'tmp', 'fixture-codex');

export function stageInventory(profile, cli) {
  assert.equal(process.platform, 'win32');
  for (const dir of [profile, cli, join(profile, 'tmp')]) {
    assert.equal(realpathSync(dir), dir);
    assert(lstatSync(dir).isDirectory());
  }
  assert(lstatSync(join(profile,'.studio-qa')).isFile());
  assert(!existsSync(join(profile,'.studio-native')) && !existsSync(join(profile,'.studio-installed-clis')));
  assert(!existsSync(installed(profile)));
  const stub = join(cli, 'codex.exe');
  assert(lstatSync(stub).isFile() && realpathSync(stub) === stub);
  copyFileSync(stub, join(cli,program), constants.COPYFILE_EXCL);
  writeFileSync(failed(profile), '1', { flag:'wx' });
}

async function see(driver,key) {
  const wheel = scroller(driver, 'connections-scroll');
  const start = Date.now();
  for (;;) {
    const { controls } = await driver.until(s => s.controls[key], 'Find ' + key);
    const [left, top, width, height] = controls['connections-scroll'];
    const [x, y, w, h] = controls[key];
    assert(x >= left - 2 && x + w <= left + width + 2, 'Fit ' + key);
    if (y >= top && y + h <= top + height) return;
    assert(Date.now() - start < 12000, 'Scroll to ' + key);
    await wheel(y + h/2 - top - height/2);
  }
}

function places(saved) {
  const {fleet,preferences}=saved().meta;
  const host=fleet.environments.find(e=>e.platform==='windows');
  const wsl=fleet.environments.find(e=>e.distribution==='Studio QA');
  const offline=fleet.environments.find(e=>e.distribution==='Studio Offline');
  for(const place of [wsl, offline]) {
    assert(place?.platform==='wsl' && place.discoveredOn===host.id && place.computerId===host.computerId);
  }
  const profiles=provider=>fleet.connections.filter(c=>c.environmentId===wsl.id &&
    fleet.accounts.find(a=>a.id===c.accountId)?.provider===provider);
  return {fleet,preferences,host,wsl,offline,profiles};
}

const provider = (state,id,agent)=>state.inventory.managed.find(p=>p.id===id)?.providers.find(p=>p.id===agent);
const ready = s=>s.ready && !s.saving && !s.inventory.checking && !s.inventory.installing && !s.failedSave;

export async function nativeInventory(driver) {
  const { press, until, saved, shot, profile } = driver;
  await until(s=>ready(s) && s.inventory.managed.length===2 && s.accounts.count===5, 'Discover two test distributions');
  await press('connections');
  const start = await until(s=>s.page==='Connections' && ready(s),'Finish inventory checks');
  const {wsl,offline,profiles}=places(saved);
  const state=id=>start.inventory.managed.find(p=>p.id===id);
  assert.equal(state(wsl.id).state,'WSL running');
  assert.equal(state(offline.id).state,'WSL stopped');
  assert(state(offline.id).error && !state(wsl.id).error);
  assert.equal(profiles('claude').length,1);
  assert.equal(profiles('codex').length,0);
  assert.equal(profiles('gemini').length,0);
  assert(provider(start,wsl.id,'claude').installed);
  assert(!provider(start,wsl.id,'codex').installed);
  const key='install-codex-'+wsl.id;
  assert.deepEqual(Object.keys(start.controls).filter(k=>/^install-(codex|claude|gemini)-/.test(k)),[key]);
  assert(!existsSync(installed(profile)));
  await see(driver,key);
  await shot('inventory-wsl');
  await press(key);
  await until(s=>ready(s) && s.inventory.failed===1 && s.controls[key], 'Report rejected WSL installation');
  assert(lstatSync(failed(profile)).isFile());
  assert(!existsSync(installed(profile)));
  await shot('inventory-failed');
  unlinkSync(failed(profile));
  await see(driver,key);
  await press(key);
  const done = await until(s=>ready(s) && !s.inventory.failed && s.accounts.count===7
    && !s.controls[key] && provider(s,wsl.id,'codex').borrowed===2,'Retry, inspect and inherit both Codex accounts');
  assert(provider(done,wsl.id,'codex').installed && existsSync(installed(profile)));
  const next=places(saved);
  const codex=next.profiles('codex');
  assert.equal(codex.length,2);
  const known=next.preferences.distributionAccounts[wsl.id];
  for(const c of [...codex,...next.profiles('claude')]) {
    const source=next.fleet.connections.find(v=>v.environmentId===next.host.id && v.accountId===c.accountId);
    assert(c.profile==='isolated' && source && known.includes(source.id) && known.includes(c.accountId));
  }
  const id=codex[0].id;
  await see(driver,'manage-'+id);
  await shot('inventory-installed');
  await press('manage-'+id);
  await press('disconnect-'+id);
  await press('remove-connection');
  const before = await until(s=>ready(s) && !s.panel && s.accounts.count===6, 'Remove one WSL profile');
  await see(driver,'refresh-accounts');
  await press('refresh-accounts');
  await until(s=>ready(s) && !s.panel && s.accounts.count===6 && s.inventory.completed>before.inventory.completed
    && provider(s,wsl.id,'codex').borrowed===1,'Keep the disconnected profile out of WSL');
  if (process.argv.includes('--distribution-login')) {
    const { distributionLogin } = await import('./linux-login.mjs');
    await distributionLogin(driver, next.host, wsl, codex[0]);
  }
  await see(driver,'exit-connections');
  await press('exit-connections');
  await until(s=>s.page==='Chats' && ready(s),'Return to chat after installation');
  assert.deepEqual(places(saved).profiles('codex'),[codex[1]]);
  await driver.shutdown();
  await driver.start();
  await until(s=>ready(s) && s.inventory.completed>0 && s.accounts.count===6
    && provider(s,wsl.id,'codex')?.borrowed===1,'Reopen with the same distribution inventory');
  assert.deepEqual(places(saved).profiles('codex'),[codex[1]]);
  console.log('Desktop WSL inventory, refused install, successful retry and remembered disconnect passed');
}

export async function viewerInventory(driver) {
  const { press, until, saved, shot, name } = driver;
  const { wsl, profiles }=places(saved);
  const shown=profiles('codex')[0];
  assert(shown && profiles('codex').length===1);
  await press('open-nav');
  await press('connections');
  const state = await until(s=>s.page==='Connections' && ready(s) && s.accounts.count===6
    && provider(s,wsl.id,'codex')?.borrowed===1,'Display paired managed profiles');
  assert(!Object.keys(state.controls).some(k=>/^install-(codex|claude|gemini)-/.test(k)));
  assert(!Object.keys(state.controls).some(k=>k.startsWith('add-') && k.endsWith('-'+wsl.id)));
  for(const env of state.inventory.managed) {
    assert.equal(env.state,null);
    assert(env.providers.every(p=>!p.local));
  }
  await see(driver,'manage-'+shown.id);
  await shot('inventory-wsl');
  await press('manage-'+shown.id);
  await until(s=>s.panel && s.controls['disconnect-'+shown.id],'Manage the selected paired profile');
  await press('close-panel');
  await until(s=>!s.panel && s.page==='Connections','Leave remote accounts unchanged');
  console.log(name,'paired distribution inventory and native-only installation boundary passed');
}
