// GPUI release notes and synthetic update lifecycle. All inputs and receipts
// are in a freshly-created QA profile. There is no installer or release URL.
import assert from 'node:assert/strict';
import { existsSync, lstatSync, mkdirSync, readFileSync, realpathSync, renameSync, rmdirSync, unlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { scroller } from '../../../qa/scroll.mjs';
import { reveal } from '../providers/updates/qa.mjs';

function isolated(profile) {
  for (const dir of [profile, join(profile, 'tmp')]) {
    assert(lstatSync(dir).isDirectory());
    assert.equal(realpathSync(dir), dir);
  }
  assert(lstatSync(join(profile, '.studio-qa')).isFile());
  for (const name of ['.studio-native', '.studio-installed-clis', 'updates.json']) {
    assert(!existsSync(join(profile, name)));
  }
}

function write(profile, method, expected, reply, events = []) {
  isolated(profile);
  const path = join(profile, 'tmp', 'qa-' + method + '.json');
  if (existsSync(path)) assert(lstatSync(path).isFile() && realpathSync(path) === path);
  const fresh = path + '.new';
  writeFileSync(fresh, JSON.stringify({ expected, events, reply }), { flag: 'wx' });
  renameSync(fresh, path);
}

const idle = { currentVersion: '2.0.1', phase: 'idle', channel: 'stable', repliesRunning: false };
const status = (profile, state) => write(profile, 'app_update_status', {}, { Ok: state });

export function stage(profile) {
  isolated(profile);
  assert(!existsSync(join(profile, 'tmp', 'qa-update-receipt.json')));
  status(profile, idle);
}

export async function journey(driver) {
  const { profile, until, press, type, send, shot, start, shutdown, waitClosed, saved } = driver;
  const receipt = join(profile, 'tmp', 'qa-update-receipt.json');
  const readReceipt = (relaunch) => {
    isolated(profile);
    assert(lstatSync(receipt).isFile() && realpathSync(receipt) === receipt);
    assert.deepEqual(JSON.parse(readFileSync(receipt, 'utf8')), { relaunch });
    unlinkSync(receipt);
  };
  const changed = (state, phase) =>
    state.appUpdate?.phase === phase && !state.appUpdate.busy && !state.appUpdate.reading;
  const act = async (key) => {
    await reveal(driver, key);
    await press(key);
  };
  await press('settings');
  const initial = await until(s => s.page === 'Settings' && changed(s, 'idle') && s.controls['check-app-update'], 'Check manually');
  assert(!initial.appUpdate.error);
  assert.equal(initial.appUpdate.channel, 'stable');
  const current = { ...idle, phase:'current', channel:'beta', ahead:true, checkedAt:Date.now() };
  const checking = { ...current, phase:'checking', ahead:false };
  write(profile, 'set_app_update_channel', { channel:'beta' }, { Ok:idle }, [checking, current]);
  status(profile, current);
  await act('app-channel-beta');
  await until(s => changed(s, 'current') && s.appUpdate.channel==='beta', 'Keep event over stale channel response');
  await shot('app-channel');
  const failed = { ...checking, phase:'failed', message:'Fixture check unavailable.' };
  write(profile, 'check_app_update', {}, { Ok: failed }, [checking, failed]);
  await act('check-app-update');
  await until(s => changed(s, 'failed') && s.controls['check-app-update'], 'Retry failed check');
  await shot('app-check-failed');
  const progress = { ...checking, phase:'downloading', version:'2.0.2-beta.1', downloaded:12, total:24,
    notes:'Native restart and save verification.\n<em>Rendered as text</em>' };
  const ready = { ...progress, phase:'ready', downloaded:24 };
  write(profile, 'check_app_update', {}, { Ok:progress }, [checking, progress, ready]);
  status(profile, ready);
  await act('check-app-update');
  const after = await until(s => changed(s, 'ready') && s.controls['restart-update'] && s.controls['sidebar-update'],
    'Show the same package in Settings and the sidebar');
  assert(!after.appUpdate.blocked);
  assert(after.appUpdate.revision >= initial.appUpdate.revision + 7);
  await act('app-notes');
  await until(s => s.appUpdate.expanded, 'Expand update notes');
  await shot('app-ready');
  await act('codex-text');
  await driver.raw('Fixture instructions');
  await until(s => s.instructions.codex.dirty && s.appUpdate.blocked, 'Preserve edits to shared instructions');
  await press('sidebar-update');
  await pause(220);
  await until(s => s.instructions.codex.dirty && !s.appUpdate.closing, 'Keep the text editable');
  assert(!existsSync(receipt));
  await act('codex-reset');
  await until(s => !s.instructions.codex.dirty && !s.appUpdate.blocked && !s.saving, 'Discard only the synthetic instructions');
  const installing = { ...ready, phase:'installing' };
  write(profile, 'install_app_update', { relaunch:true }, { Err:'Fixture installer unavailable.' }, [installing, ready]);
  await act('restart-update');
  await until(s => changed(s, 'ready') && !s.appUpdate.closing && s.appUpdate.error &&
    s.warning && s.controls['close-warning'], 'Restore controls after installation refusal');
  readReceipt(true);
  await shot('app-refused');
  await press('close-warning');
  await press('settings');
  await until(s => s.page==='Chats' && !s.warning, 'Return to chat');
  await send('[hold]');
  await until(s => s.running===1 && s.appUpdate.blocked && !s.saving, 'Keep a running reply');
  await press('sidebar-update');
  await pause(450);
  await until(s => s.running===1 && !s.appUpdate.closing && s.appUpdate.blocked, 'Blocked button does not interrupt a reply');
  assert(!existsSync(receipt));
  await shot('app-busy');
  await press('submit');
  await until(s => !s.running && s.outcome==='cancelled' && !s.saving && !s.appUpdate.blocked, 'Cancel just the held reply');
  const id = saved().chats[0].id;
  const draft = 'Keep this draft';
  const drafts = join(profile, 'drafts.json');
  const original = join(profile, 'tmp', 'qa-update-drafts.json');
  isolated(profile);
  if (existsSync(drafts)) {
    assert(lstatSync(drafts).isFile() && realpathSync(drafts) === drafts);
    assert(!existsSync(original));
    renameSync(drafts, original);
  }
  // Block only this synthetic draft file. Neither a failed save nor an
  // explicit retry with the same fault may touch the installer.
  mkdirSync(drafts);
  try {
    await press('composer-text');
    await type(draft);
    await press('sidebar-update');
    await until(s => s.failedSave && !s.appUpdate.closing && s.draft===draft.length &&
      s.controls['save-again'], 'Keep the editor open on failed draft save');
    await shot('app-save-failed');
    await press('sidebar-update');
    await pause(380);
    await until(s => s.failedSave && !s.appUpdate.closing, 'Failed save still blocks retry');
    assert(!existsSync(receipt));
  } finally {
    assert(lstatSync(drafts).isDirectory() && realpathSync(drafts)===drafts);
    rmdirSync(drafts);
    if (existsSync(original)) renameSync(original, drafts);
  }
  const addition = ' too';
  await press('save-again');
  // The common driver aborts on any failed-save frame. First observe the
  // new atomic file and allow its acknowledgment to reach the window.
  const deadline = Date.now() + 10000;
  while (!existsSync(drafts) || !readFileSync(drafts, 'utf8').includes(draft)) {
    assert(Date.now() < deadline, 'Save retry did not replace the draft file');
    await pause(55);
  }
  await pause(280);
  await until(s => !s.failedSave && !s.saving, 'Retry durable draft save');
  write(profile, 'install_app_update', { relaunch:true }, { Ok:null }, [installing]);
  await press('composer-text');
  await type(addition);
  await press('sidebar-update');
  await waitClosed();
  readReceipt(true);
  const restored = draft + addition;
  assert(readFileSync(drafts, 'utf8').includes(restored));
  assert(!JSON.stringify(saved()).includes(restored));
  await start();
  const reopened = await until(s => changed(s, 'ready') && !s.failedSave && !s.saving && s.chats===1,
    'Reopen with a ready package');
  if (!reopened.controls['open-' + id]) await press('History');
  await press('open-' + id);
  await until(s => s.draft===restored.length && s.outcome==='cancelled', 'Reopen saved draft and completed history');
  await shot('app-restored');
  write(profile, 'install_app_update', { relaunch:false }, { Ok:null }, [installing]);
  await shutdown();
  readReceipt(false);
  assert(readFileSync(drafts, 'utf8').includes(restored));
  status(profile, idle);
  await start();
  await until(s => changed(s, 'idle') && !s.controls['sidebar-update'], 'Clear stale ready action');
  isolated(profile);
  console.log('Synthetic app channel, check, progress, restart, active reply and draft recovery passed');
}

export async function changelog(driver) {
  const { page, until, press, shot } = driver;
  const notes = readFileSync(new URL('../../../../CHANGELOG.md', import.meta.url), 'utf8');
  const versions = [...notes.matchAll(/^## ([0-9.]+) - /gm)].map(m => m[1]);
  assert(versions.length > 5);
  const items = notes.match(/^- /gm).length;
  const first = 'release-' + versions[0];
  const last = 'release-' + versions.at(-1);
  const more = 'show-releases';
  if (page) await press('open-nav');
  await press('settings');
  const initial = await until(s => s.page === 'Settings' && s.about?.releases===versions.length &&
    s.controls[first] && s.controls[more], 'Load the bundled changelog');
  assert(!initial.about.error && !initial.about.all && !initial.controls[last]);
  assert.equal(initial.about.changes, items);
  assert.equal(Object.keys(initial.controls).filter(k=>k.startsWith('release-')).length, 5);
  assert(!initial.controls['check-app-update'] && !initial.controls['app-channel-stable']);
  if (page) assert(!initial.appUpdate && !initial.controls['check-cli-updates']);
  else assert.equal(initial.appUpdate.phase, 'unavailable');
  const width = initial.width, height = initial.height;
  const wheel = scroller({ page, state:()=>({ controls:{ settings:[0,64,width,height-64] } }) }, 'settings');
  const show = async (key, center = false) => {
    if (!page) return reveal(driver, key);
    const start = Date.now();
    let lastY;
    for (;;) {
      const state = await until(s=>s.controls[key], 'Find ' + key);
      const [x,y,w,h] = state.controls[key];
      assert(x>=-1 && x+w<=state.width+1, 'Fit ' + key);
      if (y>64 && y+h<state.height-4 && (!center || y<state.height*.5 || y===lastY)) return;
      assert(Date.now()-start<65000, 'Scroll to ' + key + ' from ' + y);
      lastY = y;
      await wheel(y+h/2-state.height*(center ? .3 : .5));
    }
  };
  await show(first, true);
  await shot('about');
  await press(first);
  await until(s=>s.about.toggled===1, 'Collapse current release');
  await show(more);
  await press(more);
  await until(s=>s.about.all && s.controls[last], 'Show every release');
  await show(last);
  await press(last);
  await until(s=>s.about.toggled===2, 'Expand earliest release');
  await show(last, true);
  await shot('about-earliest');
  await show(more);
  await press(more);
  await until(s=>!s.about.all && !s.controls[last], 'Show fewer releases');
  if (!page) {
    await press('settings');
    await until(s=>s.page==='Chats', 'Leave settings');
  }
  console.log('Bundled changelog, version, groups, disclosure and release list passed', versions.length, items);
}
