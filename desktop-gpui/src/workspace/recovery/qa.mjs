// Isolated desktop only. A clean CLI fixture owns every file below.
// The disposable host exits itself, never another process.
import assert from 'node:assert/strict';
import { existsSync, lstatSync, readFileSync, readdirSync, realpathSync, unlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { client } from '../../../qa/native-access.mjs';

let opening = true;
let lostWrite = false;

function mark(dir, name) {
  assert(lstatSync(dir).isDirectory() && dir === realpathSync(dir));
  writeFileSync(join(dir, name), '', { flag: 'wx' });
}
function release(dir, name) {
  const file = join(dir, name);
  if (existsSync(file)) {
    assert(lstatSync(file).isFile() && file === realpathSync(file));
    unlinkSync(file);
  }
}
async function wait(check, label, ms = 12000) {
  const end = Date.now() + ms;
  while (!(await check())) {
    assert(Date.now() < end, label);
    await pause(40);
  }
}
export function stage(profile, cli) {
  assert(lstatSync(join(profile, '.studio-qa')).isFile());
  for (const name of ['.studio-recovery', 'fail-open_workspace', 'panic-native_window']) mark(cli, name);
}

export function expected(s) {
  return (opening && s.error && !s.ready && !s.failedSave) ||
    (lostWrite && s.failedSave && s.ready && !s.error);
}

export async function startup({ until, press, shot, activate }) {
  if (!opening) return;
  await until(s => s.error && !s.ready && s.controls['startup-retry'], 'Offer retry after a failed open');
  await activate();
  await shot('open-failed');
  await press('startup-retry');
  await until(s => !s.error && s.ready, 'Retry the same profile');
  opening = false;
}

function inspect(files) {
  for (const file of files) {
    const text = readFileSync(file, 'utf8');
    assert(!/through a stall|Private text|keep typing|Waiting for input|\[hold\]/i.test(text));
    const report = JSON.parse(text);
    if (report.kind === 'windowCalls') {
      assert(report.afterMs >= 13000);
      assert(report.calls.length);
      assert(!report.dump);
      for (const entry of report.calls) {
        assert.deepEqual(Object.keys(entry).sort(), ['command', 'waitedMs']);
        assert(Number.isInteger(entry.waitedMs));
      }
    }
    if (report.kind === 'panic') {
      assert(!report.endedApp);
      assert(report.panic.includes('Synthetic host panic'));
    }
  }
}

async function windowControls(d) {
  const { state, window, place, current, press, until, shot } = d;
  const resize = async (width, height, x = 23, y = 19) => {
    const w = window();
    const s = state();
    assert(await place(x, y,
      Math.round(w.width + (width - s.width) * s.scale),
      Math.round(w.height + (height - s.height) * s.scale)));
    await until(s => Math.abs(s.width-width)<1 && Math.abs(s.height-height)<1, 'Move and resize the workspace');
    const latest = await current();
    assert.equal(latest.x, x);
    assert.equal(latest.y, y);
  };
  const bounds = async () => {
    const {x, y, width, height} = await current();
    return { x, y, width, height };
  };
  const fullscreen = async (maximized) => {
    assert.equal(state().fullscreen, false);
    assert.equal(state().maximized, maximized);
    const before = await bounds();
    d.input('fullscreen');
    await until(s => s.fullscreen && !s.maximized, 'Enter full screen on the private desktop');
    await wait(async () => (await bounds()).height !== before.height, 'Use the complete display');
    await shot(maximized ? 'maximized-fullscreen' : 'native-fullscreen');
    d.input('fullscreen');
    await until(s => !s.fullscreen && s.maximized === maximized, 'Restore the previous maximize state');
    await wait(async () => {
      const after = await bounds();
      return Object.keys(before).every(k => before[k] === after[k]);
    }, 'Restore the previous window position and size');
    assert.deepEqual(await bounds(), before);
  };
  await resize(690, 530);
  const initial = await bounds();
  await shot('native-minimum');
  const small = state();
  assert.equal(small.searchHint, 'Search', 'Use the compact search hint at minimum size');
  for (const key of ['Close','Maximize','Minimize','composer-text','submit','settings','connections']) {
    const [x,y,w,h] = small.controls[key] ?? [];
    assert(x>=-1 && y>=-1 && w>0 && h>0 && x+w<=small.width+1 && y+h<=small.height+1,
      key + ' is not reachable at the window minimum');
  }
  await press('connections');
  await until(s=>s.page==='Connections' && s.controls['exit-connections'], 'Open Connections at minimum size');
  await press('exit-connections');
  await until(s=>s.page==='Chats','Back at minimum size');
  await press('settings');
  await until(s=>s.page==='Settings','Open Settings at minimum size');
  await press('settings');
  await until(s=>s.page==='Chats','Close Settings at minimum size');
  await press('composer-text');
  const [left, top, , h] = state().controls.home;
  const point = [left + 49, top + h / 2].map(v => Math.round(v * state().scale));
  // The hidden desktop does not own hardware input and Windows will not
  // start a real drag there. Require the actual HTCAPTION response first,
  // then simulate its path by moving only the verified test HWND. No
  // pointer or foreground APIs, and no process-wide placement settings.
  const probe = client(d);
  assert.deepEqual(probe('hit', '', point).hits, [2], 'Wordmark starts a caption region');
  for (const [dx, dy] of [[11, 7], [29, 14], [47, 21]]) {
    const x = initial.x + Math.round(dx * state().scale);
    const y = initial.y + Math.round(dy * state().scale);
    assert(await place(x, y, initial.width, initial.height));
    await wait(async () => {
      const actual = await current();
      return actual.x === x && actual.y === y;
    }, 'Move the hidden window along the test path');
    assert.deepEqual(await bounds(), { ...initial, x, y });
  }
  const minimum = await bounds();
  // GPUI suppresses a duplicate WM_MOUSEMOVE at exactly the last
  // client coordinate after a repaint. Require two real neighboring
  // physical columns and end on the original wordmark pixel.
  assert.deepEqual(probe('hit', '', [point[0] - 1, point[1], ...point]).hits,
    [2, 2], 'Wordmark remains a caption after moving');
  console.log('Moved the minimum window after checking HTCAPTION', { initial, minimum });
  await shot('native-caption-position');
  await fullscreen(false);
  await press('Maximize');
  await until(s=>s.maximized&&s.width>720&&s.height>550, 'Maximize the child desktop window');
  await until(s => s.searchHint === 'Search conversations', 'Restore full search hint');
  await shot('native-maximized');
  await fullscreen(true);
  await press('Maximize');
  await until(s=>Math.abs(s.width-690)<1 && Math.abs(s.height-530)<1,'Restore prior window bounds');
  assert.deepEqual(await bounds(), minimum);
  await press('Minimize');
  await wait(async()=> (await current()).minimized,'Minimize the child desktop window');
  await d.restore();
  await d.activate();
  await wait(async()=> !(await current()).minimized, 'Restore the child desktop window');
  assert.deepEqual(await bounds(), minimum);
  await resize(1200, 760, minimum.x, minimum.y);
  const stamp = await bounds();
  return async () => {
    assert.equal((await current()).window, d.handle, 'Same HWND through recovery');
    assert.deepEqual(await bounds(), stamp, 'Preserve the moved placement through recovery');
  };
}

export async function journey(d) {
  const { profile, cli, press, until, state, shot, send, type, saved }=d;
  const files = kind => {
    const folder=join(profile, 'diagnostics');
    return existsSync(folder) ? readdirSync(folder).filter(file=>file.endsWith('-'+kind+'.json')).map(file=>join(folder,file)) : [];
  };
  const reports = kind => files(kind).map(file=>JSON.parse(readFileSync(file, 'utf8')));
  const turns = () => readdirSync(cli).filter(file=>file.startsWith('turn-')).length;
  const blocked = method => wait(()=>existsSync(join(cli,'held-'+method)), 'Hold '+method);
  const original=state().recovery.pid;
  await wait(()=>files('panic').length,'Caught native command panic');
  await until(s=>s.warning && s.controls['close-warning'],'Show the recovered command failure');
  await press('close-warning');
  assert.equal(reports('panic')[0].processId, original);
  const verifyPlacement = await windowControls(d);
  await until(s=>s.ready&&!s.saving&&!s.failedSave,'Finish opening');
  const marker = 'Through a stall';
  mark(cli,'hold-native_window');
  mark(cli,'hold-save_workspace_patch');
  try {
    await send('[hold]');
    await blocked('native_window');
    await blocked('save_workspace_patch');
    await until(s => s.controls['reply-waiting'] && s.running===1,'Display live dots before the first message');
    await shot('before-provider');
    await wait(()=>turns()===1, 'A stalled save must not keep a reply from starting', 20000);
    await until(s => !s.controls['reply-waiting'] && s.running===1, 'Hide the dots after the first activity');
    await press('composer-text');
    await type(marker);
    await until(s=>s.recovery.stalled && s.controls['reload-stalled'] && s.running===1,'Visible window misses four checks',30000);
    await shot('host-stalled');
    await press('reload-stalled');
    await until(s=>s.window.reloads===1 && s.running===1 && s.draft===marker.length, 'Rebuild editors while the host status call waits');
    await verifyPlacement();
    await wait(()=>reports('windowCalls').some(r=>r.calls.some(c=>c.command==='native_window')), 'Local window call diagnostic');
    release(cli,'hold-native_window');
    await until(s=>!s.recovery.stalled && s.recovery.late && s.running===1 && s.draft===marker.length,
      'Keep the late save warning while other requests resume',26000);
    await shot('save-stalled');
    await verifyPlacement();
    await wait(()=>reports('windowCalls').some(r=>r.calls.some(c=>c.command==='save_workspace_patch'&&c.waitedMs>=29000)),
      'Local save wait diagnostic');
  } finally {
    release(cli,'hold-native_window');
    release(cli,'hold-save_workspace_patch');
  }
  await until(s=>!s.saving && !s.recovery.late && !s.recovery.stalled && s.running===1, 'Finish only the pending save');
  assert.equal(turns(),1);
  await press('steer');
  await until(s=>!s.running && !s.draft && s.outcome==='complete' && !s.saving, 'Finish the one original stream');
  const chat=saved().chats[0];
  assert.equal(chat.messages.length,2);
  assert.equal(chat.messages[1].steering.length,1);

  const text='Private text';
  const extra=' keep typing';
  const drafts=()=>readFileSync(join(profile,'drafts.json'),'utf8');
  // Arm the fault for exactly one final keystroke. An older save timer
  // may otherwise commit a partial prefix while the driver is still typing.
  await press('composer-text');
  const prefix = text.slice(0,-1);
  await type(prefix);
  await wait(()=>drafts().includes(prefix), 'Save the draft prefix');
  await until(s=>!s.saving && !s.failedSave && s.draft===prefix.length, 'Complete the prefix write');
  lostWrite=true;
  mark(cli,'lose-save_drafts');
  await type(text.slice(-1));
  await until(s=>s.recovery.lost && s.failedSave && s.controls['reconnect-host'] && s.draft===text.length,'Keep the editor after losing a draft acknowledgement');
  assert(drafts().includes(text));
  await shot('host-exited');
  await d.secondInstance();
  await verifyPlacement();
  await press('composer-text');
  await type(extra);
  await press('Close');
  await until(s=>s.recovery.error && s.recovery.lost && !s.appUpdate.closing,'Refuse to close over unsaved edits');
  mark(cli,'fail-open_workspace');
  await press('reconnect-host');
  await wait(()=>!existsSync(join(cli,'fail-open_workspace')), 'Injected reconnect failure');
  await until(s=>s.recovery.lost && !s.recovery.connecting && s.recovery.error && s.draft===text.length+extra.length,
    'A failed reconnect must preserve the editor');
  await shot('reconnect-failed');
  await press('reconnect-host');
  await until(s=>!s.recovery.lost && !s.recovery.error && !s.saving && !s.failedSave && s.recovery.pid!==original && s.draft===text.length+extra.length,
    'Reconnect and save the latest local edit');
  lostWrite=false;
  assert(drafts().includes(text+extra));
  assert.equal(turns(),1);
  await until(s=>!s.warning,'Clear the stopped-host warning after recovery');
  await shot('reconnected');

  mark(cli,'hold-save_drafts');
  const suffix=' safely';
  try {
    await press('composer-text');
    await type(suffix);
    await blocked('save_drafts');
    await press('Close');
    await until(s=>s.appUpdate.closing,'Wait for the outstanding draft before close');
    await until(s=>!s.appUpdate.closing && s.warning && s.draft===text.length+extra.length+suffix.length,
      'Return control when the draft write stays blocked',8000);
  } finally {
    release(cli,'hold-save_drafts');
  }
  const restored=text+extra+suffix;
  await wait(()=>drafts().includes(restored), 'Flush the final pending draft');
  await d.shutdown();
  inspect([...files('panic'),...files('windowCalls')]);
  await d.start();
  const reopened=await until(s=>s.chats===1&&!s.saving,'Reopen saved chat');
  if(!reopened.controls['open-'+chat.id]) await press('History');
  await press('open-'+chat.id);
  await until(s=>s.draft===restored.length && s.outcome==='complete', 'Reopen durable edits without replaying the reply');
  assert.equal(saved().chats[0].messages.length,2);
  assert.equal(turns(),1);
  await shot('recovered-profile');
  console.log('Window controls, panic details, held save and reply, stalled request, lost acknowledgement, failed reconnect and durable recovery passed');
}
