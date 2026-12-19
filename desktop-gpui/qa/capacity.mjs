// The broker, resource sampler and settings are live in the private QA process.
// Only historical receipts are synthetic. Power actions do not belong in this run.
import assert from 'node:assert/strict';
import { readFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { preferences } from './preferences.mjs';

export async function capacity({ profile, state, press, input, until, type, shot }) {
  assert(existsSync(join(profile, '.studio-qa')));
  const wait = (test, name) => until((s) => test(s.pc, s), name, 12000);
  const hit = (id) => press('pc-' + id);
  const end = () => input('wheel', 600, 420, -12000);
  const close = async () => {
    await hit('close');
    await wait((p) => !p.modal, 'Close capacity panel');
  };
  const visible = (s, id, ceiling = 95) => {
    const r = s.controls['pc-' + id];
    return r && r[1] > ceiling && r[1] + r[3] < s.height - 20;
  };
  await wait((p, s) => p.local && p.meters === 3 && p.settings &&
    s.controls['pc-reservations'], 'Read machine meters and local settings');
  assert.equal(state().pc.settings.lullMinutes, 3);
  assert.equal(state().pc.armed, false);
  await press('composer-text');
  await type('/reservations ');
  await press('submit');
  await wait((p, s) => p.modal === 'Reservations' && p.history === 2 &&
    !s.draft && s.controls['pc-record-0'], 'Load history through the slash command');
  assert.equal(state().pc.historyError, false);
  if (!visible(state(),'record-0')) end();
  await wait((_, s) => visible(s, 'record-0'), 'Reveal the latest receipt');
  await shot('pc-history');
  const offset = state().pc.scroll;
  await hit('record-0');
  await wait((p, s) => p.selected && s.controls['pc-previous'] && p.scroll === 0,
    'Select the latest receipt');
  await shot('pc-record');
  end();
  await wait((p) => p.selected && p.scroll < 0, 'Scroll to process breakdown');
  await shot('pc-summary');
  await hit('previous');
  await wait((p, s) => p.selected && s.controls['pc-next'] && p.scroll === 0,
    'Read earlier receipt');
  await hit('next');
  await wait((p, s) => p.selected && s.controls['pc-previous'], 'Read later receipt again');
  await hit('all');
  await wait((p) => !p.selected && Math.abs(p.scroll - offset) < 3, 'Restore history position');
  input('escape');
  await wait((p) => !p.modal, 'Dismiss reservations');
  await hit('reservations');
  await wait((p, s) => p.modal === 'Reservations' && p.history === 2 && p.scroll === 0 &&
    s.controls['pc-close'], 'Open from sidebar');
  await close();
  await hit('resources');
  await wait((p, s) => p.modal === 'Resources' && p.tiles === 3 &&
    p.owners != null && s.controls['pc-close'], 'Inspect native resource details');
  if (!visible(state(), 'sort-Memory')) end();
  await wait((_, s) => visible(s, 'sort-Memory'), 'Inspect usage by owner');
  await hit('sort-Memory');
  await wait((p) => p.column === 'memory', 'Sort by memory');
  await hit('sort-GpuMemory');
  await wait((p) => p.column === 'gpuMemory', 'Sort by GPU memory');
  await close();
  await press('settings');
  await until((s) => s.page === 'Settings', 'Open Settings');
  // Settings can extend past the reservation field, including release
  // history. Scroll the actual gutter to the field instead of to the end.
  const { show } = preferences({
    press, input, until: async (...args) => { await until(...args); return state(); },
  });
  await show('pc-settings');
  await wait((_, s) => visible(s, 'settings', 42), 'Find hold duration');
  await hit('settings');
  input('down');
  await shot('pc-settings');
  input('enter');
  await wait((p) => !p.settingsBusy && p.settings?.lullMinutes === 5, 'Persist duration');
  const file = join(profile, 'reservations', 'settings.json');
  assert.equal(JSON.parse(readFileSync(file, 'utf8')).lullMinutes, 5);
  assert.equal(state().pc.settingsError, false);
  await press('settings');
  await until((s) => s.page === 'Chats', 'Return to chat');
  assert.equal(state().pc.armed, false);
  console.log('Native resource sorting, reservation history, settings and position passed');
}
