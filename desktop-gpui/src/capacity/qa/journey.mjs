// Driver for the isolated native product harness. This requires the private
// event interceptor described in the guide. Never send power commands to the OS.
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';

export async function exerciseCapacity({
  fixture,
  relay,
  profile,
  until,
  press,
  type,
  input,
  shot,
}) {
  assert(existsSync(join(profile, '.studio-qa')));
  const device = testDevice(relay);
  const { ids } = fixture;
  const read = (p, name) => until((s) => p(s.pc, s), name);
  const ready = await read(
    (p, s) => p.local && p.power && p.meters === 3 && p.settings && s.controls['pc-reservations'],
    'Local host and sample',
  );
  assert(ready.powerLab?.mocked > 0, 'The simulated resource and power sink must be installed');
  assert.equal(ready.powerLab.armed, false);
  assert.equal(ready.powerLab.submitted, 0);
  assert.equal(ready.pc.settings.lullMinutes, 3);
  const hit = (key) => press('pc-' + key);
  const visible = (s, key, min = 110, max = s.height - 55) => {
    const bounds = s.controls['pc-' + key];
    return bounds && bounds[1] >= min && bounds[1] + bounds[3] < max;
  };
  const wheel = (delta) => input('wheel', 600, 420, delta);
  const closed = () => read((p) => !p.modal && !p.countdown, 'Dialog closed');
  const modal = (name) =>
    read((p, s) => p.modal === name && s.controls['pc-close'], 'Show ' + name);
  await shot('pc-baseline');
  await press('History');
  await until((s) => s.controls['open-' + ids.ui] && s.navigation.history, 'Prior desktop session');
  input('search');
  await read(
    (p) => p.revision >= 32 && p.mail === 3 && p.running >= 4 && p.waits > 1,
    'Receive a broker event',
  );
  await read((p) => !p.arriving, 'Settle the mail overlay');
  await press('open-' + ids.ui);
  await read((p, s) => s.controls['pc-wait'] && s.controls['pc-wait-menu'], 'Held user turn');
  await shot('pc-wait');
  await hit('wait-menu');
  await modal('Reservations');
  const live = await read(
    (p, s) => p.history === 2 && p.live >= 5 && visible(s, 'owner-0'),
    'Load isolated broker history and resolve the owner',
  );
  assert.equal(live.pc.historyError, false);
  await shot('pc-live');
  await hit('owner-0');
  await read(
    (p, s) =>
      !p.modal && s.controls['pc-wait'] && s.controls['pc-blocking-0'] && s.session > live.session,
    'Navigate to the draining owner',
  );
  await shot('pc-measure');
  await hit('blocking-0');
  await read((p, s) => s.controls['pc-active'] && s.controls['pc-running-menu'], 'An active build');
  await shot('pc-active');
  await hit('running-menu');
  await modal('Reservations');
  wheel(-12000);
  const history = await read(
    (p, s) => p.scroll < 0 && visible(s, 'record-0'),
    'Scroll to measurements',
  );
  await shot('pc-history');
  await hit('record-0');
  await read(
    (p, s) => p.selected && s.controls['pc-previous'] && p.scroll === 0,
    'Review the measurement',
  );
  await shot('pc-detail');
  wheel(-12000);
  await read((p) => p.selected && p.scroll < 0, 'Scroll to process details');
  await shot('pc-processes');
  await hit('previous');
  await read(
    (p, s) => p.selected && s.controls['pc-next'] && p.scroll === 0,
    'Review an earlier measurement',
  );
  await hit('next');
  await read((p, s) => p.selected && s.controls['pc-previous'], 'Return to later measurement');
  await hit('all');
  await read(
    (p) => !p.selected && Math.abs(p.scroll - history.pc.scroll) < 3,
    'Keep the previous reading position',
  );
  input('escape');
  await closed();
  await hit('reservations');
  await read(
    (p, s) => p.modal === 'Reservations' && p.scroll === 0 && visible(s, 'owner-0'),
    'Footer gauge',
  );
  await hit('close');
  await closed();
  input('search');
  await read((p) => p.revision === 33 && !p.mail && !p.arriving, 'Consume the mail event');
  await hit('resources');
  await modal('Resources');
  await read((p) => p.tiles === 3 && p.owners === 4, 'History snapshot');
  await shot('pc-resources');
  wheel(-12000);
  await read((p, s) => visible(s, 'sort-Memory'), 'Scroll to ownership');
  await hit('sort-Memory');
  await read((p) => p.column === 'memory', 'Sort by memory');
  await hit('sort-GpuMemory');
  await read((p) => p.column === 'gpuMemory', 'Sort by GPU memory');
  const who = 'chat:' + ids.app;
  await hit('programs-' + who);
  await read((p) => p.expanded === 1, 'Expand processes');
  await shot('pc-programs');
  await hit('resource-chat-' + who);
  await read((p, s) => !p.modal && s.controls['pc-active'], 'Navigate from process to chat');
  await press('settings');
  await until((s) => s.page === 'Settings', 'Open settings');
  wheel(-12000);
  await read((p, s) => visible(s, 'settings', 42, s.height - 18), 'Find the hold setting');
  await hit('settings');
  input('down');
  await shot('pc-settings');
  input('enter');
  const updated = await read(
    (p) => !p.settingsBusy && p.settings?.lullMinutes !== 3,
    'Confirm the new wait time',
  );
  assert.equal(updated.pc.settingsError, false);
  const settings = JSON.parse(readFileSync(join(profile, 'reservations', 'settings.json'), 'utf8'));
  assert.equal(settings.lullMinutes, updated.pc.settings.lullMinutes);
  await press('settings');
  await until((s) => s.page === 'Chats', 'Close settings');

  // Reject regular executables even if the driver was given an isolated path.
  const intercepted = await read(
    (p, s) => s.powerLab?.mocked > 1 && !p.countdown && !p.armed && s.controls['pc-power'],
    'Confirm the power test sink',
  );
  assert.deepEqual([intercepted.powerLab.armed, intercepted.powerLab.submitted], [false, 0]);
  await hit('power');
  await read(
    (p, s) =>
      p.watch.phase === 'counting' && p.countdown && s.powerLab.armed && s.controls['pc-cancel'],
    'Arm intercepted countdown',
  );
  await shot('pc-countdown');
  input('escape');
  await read(
    (p, s) => !p.armed && !s.powerLab.armed && !s.powerLab.submitted,
    'Disarm by keyboard',
  );
  await press('composer-text');
  const draft = 'Keep this before shutdown';
  await type(draft);
  await hit('power');
  const check = await read(
    (p, s) => p.countdown && s.powerLab.armed && s.controls['pc-now'],
    'Restart intercepted countdown',
  );
  assert.equal(check.powerLab.submitted, 0);
  await hit('now');
  await read(
    (p, s) => s.powerLab.submitted === 1 && p.countdown && !s.saving,
    'Host says new work started. Resume watching',
  );
  await hit('cancel');
  await read(
    (p, s) => !p.countdown && !p.armed && !s.powerLab.armed && s.powerLab.submitted === 1,
    'Cancel without another submission',
  );
  const saved = await device.call('v1/drafts/read', { since: 0 });
  assert(
    saved.drafts.some((item) => item.text === draft),
    'The isolated draft reached the separate relay',
  );
  assert(relay.counts.get('POST /v1/drafts/write') >= 1);
  assert.equal(relay.counts.get('GET /v1/state'), undefined);
  await shot('pc-resumed');
  console.log(
    'Passed native reservations, resources, settings, simulated shutdown and loopback saved-draft journey.',
  );
}
