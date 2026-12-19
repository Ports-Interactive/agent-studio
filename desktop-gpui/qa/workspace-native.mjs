// Drive the actual GPUI window on an isolated Windows desktop. The helper gets a synthetic
// home, test CLI directory and private profile. No access to the user's active window.
import { guardFixture } from './fixture-guard.mjs';
import { checkTinyImage, reachFile, screenCard } from './visible-file.mjs';
import { replyJourney } from './reply-journeys.mjs';
import { hiddenDesktop } from '../../scripts/hidden-desktop.mjs';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
import {
  constants,
  copyFileSync,
  unlinkSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  realpathSync,
  readFileSync,
  readdirSync,
  writeFileSync,
} from 'node:fs';
import { resolve, join, dirname, delimiter } from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';

const top = fileURLToPath(new URL('../', import.meta.url));
const folder = resolve(top, '../artifacts/gpui');
mkdirSync(folder, { recursive: true });
const out = mkdtempSync(join(folder, 'product-'));
console.log(out);
const target = JSON.parse(
  execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'], {
    cwd: top,
  }),
).target_directory;
// Pin this journey to one binary. Windows keeps a running image locked.
const executable = resolve(target, process.argv.includes('--debug') ? 'debug' : 'release', 'studio-gpui.exe');
const exe = join(out, 'studio-gpui.exe');
const fixture = process.argv.find((a) => /^--fixture=desktop-\d+$/.test(a));
const dir = fixture
  ? resolve(top, '../artifacts/qa', fixture.split('=')[1])
  : join(out, 'workspace');
const revision = process.argv.find(a=>/^--revision=(fork|imports|device|files|rewind)$/.test(a))?.split('=')[1];
const viewerRevisions = process.argv.includes('--viewer-revisions');
const portability = process.argv.includes('--portability');
const storageCase = process.argv.find(a => a.startsWith('--storage='))?.split('=')[1];
if (process.argv.some(a => a === '--artifact-revisions' || a === '--published-pages')) {
  assert(!fixture && !revision && !viewerRevisions && !portability && !storageCase &&
    dir === join(out, 'workspace'), 'Artifact QA requires a fresh disposable profile');
}
let historyData;
if (revision || viewerRevisions || portability || storageCase) {
  assert(!fixture, 'History tests require a new isolated profile');
  const {createHistory} = await import('../host/history.mjs');
  historyData = await createHistory(dir, undefined, {device:revision==='device'});
} else if (!fixture)
  execFileSync(process.execPath, ['host/fixture.mjs', dir], {
    cwd: top,
    stdio: ['ignore', 'pipe', 'inherit'],
    windowsHide: true,
  });
const profile = realpathSync(join(dir, 'profile'));
const cli = realpathSync(join(dir, 'cli'));
assert.ok(existsSync(join(profile, '.studio-qa')));
assert.equal(profile, join(dir, 'profile'));
assert.equal(cli, join(dir, 'cli'));
const fileLinks = process.argv.includes('--context-links') && await import('../src/workspace/accounts/sharing.mjs');
if (fileLinks) {
  assert(!fixture && !historyData && !process.argv.includes('--web-only'), 'Requires a new managed login fixture');
  fileLinks.stage(profile);
}
const terminalLogin = process.argv.includes('--terminal-login') && await import('../src/workspace/accounts/terminal.mjs');
if (terminalLogin) {
  assert(!fixture && !historyData && !process.argv.includes('--web-only'), 'Requires a new local terminal fixture');
  terminalLogin.stage(profile);
}
const fleet = process.argv.includes('--fleet') && await import('../src/workspace/accounts/qa.mjs');
if (fleet) {
  assert(!fixture && !historyData, 'Requires a new CLI fixture');
  fleet.stageFleet(profile);
}
const inventory = process.argv.includes('--inventory');
const cliUpdates = process.argv.includes('--cli-updates') && await import('../src/workspace/providers/updates/qa.mjs');
const about = process.argv.includes('--about');
const appUpdates = process.argv.includes('--app-updates') && await import('../src/workspace/app_updates/qa.mjs');
const recovery = process.argv.includes('--recovery') && await import('../src/workspace/recovery/qa.mjs');
if (recovery) {
  assert(!fixture && !storageCase && !cliUpdates && !appUpdates && !historyData && !inventory && !about,
    'Recovery requires a fresh isolated QA profile');
  recovery.stage(profile, cli);
}
if (appUpdates) {
  assert(!fixture && !storageCase && !cliUpdates && !inventory && !about, 'App updates require a fresh QA profile');
  appUpdates.stage(profile);
}
if (cliUpdates) {
  assert(!fixture && !inventory && !storageCase, 'CLI checks require a new dedicated QA profile');
  cliUpdates.stage(profile, cli);
}
if (inventory) {
  assert(!fixture, 'Requires a fresh inventory test profile');
  const { stageInventory } = await import('../src/workspace/providers/qa.mjs');
  stageInventory(profile, cli);
}
let storage;
if (storageCase) {
  const { prepareStorage } = await import('../src/portability/storage.mjs');
  storage = prepareStorage(storageCase, profile, historyData, saved);
}
if (process.argv.includes('--titles') || process.argv.includes('--instructions')) {
  assert(!fixture, 'Requires a fresh isolated profile');
  writeFileSync(join(profile, '.fixture-metadata'), '1', {flag:'wx'});
}
if (process.argv.includes('--aggregate-ownership')) {
  assert(!fixture && process.argv.includes('--account-credits') &&
    process.argv.includes('--native-only') && !process.argv.includes('--web-only'),
    'Aggregate ownership requires a fresh native-only account fixture');
  const { delayMeter } = await import('./usage.mjs');
  delayMeter(profile);
}
if (process.argv.includes('--delayed-meter')) {
  assert(!fixture && process.argv.includes('--usage'), 'Delayed usage requires a fresh QA profile');
  const { delayMeter } = await import('./usage.mjs');
  delayMeter(profile);
}
if (process.argv.includes('--account-wait')) {
  assert(!fixture && process.argv.includes('--workflow-worker') && !process.argv.includes('--balance'),
    'Account wait requires a fresh workflow fixture');
  const { stageBalance } = await import('../src/workspace/balancing/qa/journey.mjs');
  stageBalance(profile);
}
let balance;
if (process.argv.includes('--balance')) {
  assert(!fixture, 'Account balancing requires a fresh QA profile');
  const { stageBalance } = await import('../src/workspace/balancing/qa/journey.mjs');
  balance = stageBalance(profile);
}
const repositoryCase = process.argv.find((arg) =>
  /^--repositories=(checkout|serial|parallel|viewer|busy)$/.test(arg))?.split('=')[1];
let project;
if (repositoryCase) {
  assert(!fixture, 'Git tests require a fresh QA profile');
  const { createProject } = await import('../host/project.mjs');
  project = await createProject(profile);
}
const checkCapacity = process.argv.includes('--capacity');
if (checkCapacity) {
  assert(!fixture, 'Capacity requires a fresh isolated profile');
  const { stageCapacity } = await import('../src/capacity/qa/fixture.mjs');
  stageCapacity(profile);
}
let selectedCli = cli;
if (process.argv.includes('--contexts')) {
  assert(!fixture, 'Requires a fresh test profile');
  const { stageContexts } = await import('../src/contexts/qa/fixture.mjs');
  selectedCli = stageContexts(out);
}
if (process.argv.includes('--composition') || process.argv.includes('--goals')) {
  assert(!fixture, 'Requires a new QA profile');
  writeFileSync(join(profile, '.fixture-catalog'), '1', { flag: 'wx' });
}
let sample;
if(process.argv.includes('--receipts')) {
  assert(!fixture, 'Requires a new QA profile');
  const {addReceipts}=await import('./receipts.mjs');
  sample=addReceipts(profile);
} else if(process.argv.includes('--reports')) {
  assert(!fixture,'Requires a new QA profile');
  const {addReports}=await import('./reports.mjs');
  sample=addReports(profile);
}
if(process.argv.includes('--folders')){
  assert(!fixture,'Requires a fresh test profile');
  const {stageProjects}=await import('../src/composition/header/journey.mjs');
  stageProjects(profile);
}
const panic = join(out, 'panic.txt');
const env = Object.fromEntries(
  [
    'SystemDrive',
    'SystemRoot',
    'windir',
    'ComSpec',
    'PATHEXT',
    'OS',
    'PROCESSOR_ARCHITECTURE',
    'ProgramData',
    'ProgramFiles',
    'ProgramFiles(x86)',
    'ProgramW6432',
    'USERDOMAIN',
    'USERNAME',
    'NUMBER_OF_PROCESSORS',
    'PSModulePath',
  ].flatMap((k) => (process.env[k] ? [[k, process.env[k]]] : [])),
);
const home = join(profile, 'home');
if (!fixture && process.argv.some(a => ['--content','--paired-content'].includes(a))) {
  const { scenery } = await import('./gallery-data.mjs');
  scenery(join(home,'comparison'),2);
}
process.chdir(out);
copyFileSync(executable, exe, constants.COPYFILE_EXCL);
const guard = guardFixture(exe);
const desktop = hiddenDesktop({
  ...env,
  PSModuleAnalysisCachePath: join(out, 'ModuleAnalysisCache'),
  PATH: [
    dirname(process.execPath),
    join(env.SystemRoot, 'System32'),
    env.SystemRoot,
    join(env.SystemRoot, 'System32/WindowsPowerShell/v1.0'),
  ].join(delimiter),
  HOME: home,
  USERPROFILE: home,
  TMP: join(profile, 'tmp'),
  TEMP: join(profile, 'tmp'),
  LOCALAPPDATA: join(profile, 'local'),
  APPDATA: join(profile, 'roaming'),
  STUDIO_GPUI_PROFILE: profile,
  STUDIO_GPUI_TEST_CLI_DIR: selectedCli,
  ...(inventory ? { STUDIO_GPUI_TEST_INVENTORY: '1' } : {}),
  ...(appUpdates ? { STUDIO_GPUI_TEST_APP_UPDATES: '1' } : {}),
  ...(process.argv.includes('--requests') ? { STUDIO_GPUI_TEST_PAGE_FAILURE: '1' } : {}),
  STUDIO_GPUI_PROBE: '1',
  ...(portability ? { STUDIO_GPUI_TRANSCRIPT_FIXTURE: '1' } : {}),
  STUDIO_PREVIEW_LOG: panic,
});
let pid, handle, frame;
const frames = [];
const closed = async () =>
  !(await desktop.windows(pid)).some((w) => w.visible && w.window === handle);
async function shot(name) {
  if (process.argv.includes('--administration') && (name === 'failure' || frame.state?.administration?.dialog === 'Key')) return;
  await pause(350);
  await desktop.picture(handle, join(out, name + '.png'));
  console.log(name, JSON.stringify({ ...frame.state, controls: undefined }));
}
async function until(predicate, description, ms = 30000) {
  const end = Date.now() + ms;
  do {
    if (existsSync(panic)) throw new Error(readFileSync(panic, 'utf8'));
    const windows = await desktop.windows(pid);
    const window = windows.find((w) => w.visible && w.title.startsWith('['));
    if (window) {
      handle = window.window;
      const file = join(profile, 'tmp', 'geometry.json');
      if (!existsSync(file)) {
        await pause(35);
        continue;
      }
      const state = JSON.parse(readFileSync(file, 'utf8'));
      if (state.pid !== pid) {
        await pause(30);
        continue;
      }
      frame = { window, state };
      if (frames.at(-1) !== JSON.stringify(state)) frames.push(JSON.stringify(state));
      if (predicate(state)) return;
      if ((state.error || state.failedSave) && !(recovery && recovery.expected(state)) && !storage?.expected?.(state)) break;
    }
    try {
      process.kill(pid, 0);
    } catch {
      throw Error('Window exited during ' + description);
    }
    await pause(24);
  } while (Date.now() < end);
  throw Error(
    description +
      ' · ' +
      JSON.stringify({ ...frame?.state, controls: Object.keys(frame?.state?.controls || {}) }),
  );
}
async function click(x, y) {
  const {
    window,
    state: { scale, width },
  } = frame;
  const point = [
    Math.round(window.x + (window.width - width * scale) / 2 + x * scale),
    Math.round(window.y + y * scale),
  ];
  const [hit] = await desktop.hit(...point);
  assert.equal(hit?.window, handle, 'GPUI is occluded at ' + x + ', ' + y + ' by ' + hit?.class);
  const target = await desktop.click(...point);
  assert.equal(
    target.window,
    handle,
    'Expected GPUI at ' + x + ', ' + y + ', received ' + target.class,
  );
}
async function start(expected) {
  pid = guard.watch(await desktop.start(exe, out));
  if (recovery) await recovery.startup({
    press, shot, activate: () => desktop.activate(handle),
    until: async (...args) => { await until(...args); return frame.state; },
  });
  if (storage) {
    await storage.startup?.({ press, shot, activate: () => desktop.activate(handle), until });
    await until(storage.opened, 'Open isolated storage fixture');
    if (frame.state.error) return;
  } else {
    // Device history adds a fifth account from a different Claude organization.
    const expectedAccounts = terminalLogin ? terminalLogin.expected(profile) : revision === 'device' ? 5 : 4;
    if (terminalLogin && process.argv.includes('--revoked-draft') && expected?.revoked) {
      await until((s) =>
        s.ready && s.available === expectedAccounts && s.models === 0 &&
        s.auth !== 'ready' && s.composition.scratch && !s.composition.send &&
        s.balance.selected === expected.revoked && s.draft === expected.draft,
      'Restore the exact disabled terminal draft');
    } else {
      await until((s) => s.ready && s.available === expectedAccounts && s.models > 0, 'Detect the isolated accounts');
    }
  }
  await desktop.activate(handle);
  const compact = (fileLinks || terminalLogin) && process.argv.includes('--narrow');
  const [targetWidth, targetHeight] = compact ? [690, 530] : [1200, 760];
  await resizeClient(targetWidth, targetHeight);
}
async function resizeClient(targetWidth, targetHeight) {
  const {
    window,
    state: { width, height, scale },
  } = frame;
  assert(
    await desktop.place(
      handle,
      0,
      0,
      Math.round(window.width + (targetWidth - width) * scale),
      Math.round(window.height + (targetHeight - height) * scale),
    ),
  );
  await until(
    (s) => Math.abs(s.width - targetWidth) < 1 && Math.abs(s.height - targetHeight) < 1,
    'Resize to ' + targetWidth + '×' + targetHeight,
  );
}
async function shutdown() {
  await click(frame.state.width - 21, 22);
  await waitClosed();
}
async function interrupt() {
  assert(!fixture && dir === join(out, 'workspace'), 'Requires a new disposable profile');
  assert(pid && frame.state.pid === pid && !(await closed()));
  assert.equal(realpathSync(exe), join(out, 'studio-gpui.exe'));
  // This PID belongs to the copy launched on our private desktop by start().
  process.kill(pid);
  await waitClosed();
}
async function waitClosed() {
  const end = Date.now() + 10000;
  while (Date.now() < end) {
    if (await closed()) {
      try {
        process.kill(pid, 0);
      } catch {
        guard.exited(pid);
        pid = handle = null;
        return;
      }
    }
    await pause(55);
  }
  throw Error('Window did not close');
}
async function secondInstance() {
  assert(frame.state.window?.attached, 'Missing native shell handle');
  const before = frame.state.window.restored;
  const original = pid;
  const duplicate = guard.watch(await desktop.start(exe, out));
  assert.notEqual(original, duplicate);
  const untilExit = Date.now() + 15000;
  while (Date.now() < untilExit) {
    try {
      process.kill(duplicate, 0);
    } catch {
      guard.exited(duplicate);
      await until(
        (s) => s.pid === original && s.window.restored > before,
        'Activate original window',
      );
      assert(!(await closed()));
      console.log('Handed the second launch to the original GPUI window');
      return;
    }
    await pause(50);
  }
  throw Error('Second instance stayed open');
}
async function type(text) {
  const n = frame.state.draft;
  assert(await desktop.type(handle, text, 18));
  await until((s) => s.draft === n + text.length, 'Type in composer');
}
function input(action, x = 0, y = 0, delta = 0) {
  const {
    window: w,
    state: { scale, width },
  } = frame;
  execFileSync(
    join(env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
    [
      '-NoProfile',
      '-NonInteractive',
      '-File',
      join(top, 'qa/window-input.ps1'),
      '-Parent',
      String(process.pid),
      '-Application',
      String(pid),
      '-Window',
      String(handle),
      '-Action',
      action,
      '-X',
      String(Math.round(w.x + (w.width - width * scale) / 2 + x * scale)),
      '-Y',
      String(Math.round(w.y + y * scale)),
      '-Delta',
      String(delta),
    ],
    { windowsHide: true, stdio: ['ignore', 'pipe', 'inherit'] },
  );
}
async function windowJourney() {
  await send('[hold]');
  await until((s) => s.running === 1 && !s.saving && s.window.activeChat, 'Held run visibility');
  await click(603, 593);
  await type('Through two reloads');
  await until((s) => !s.saving, 'Persist draft before reload');
  const chat = saved().chats[0],
    session = saved().meta.appSessions[0].id;
  const draft = frame.state.draft;
  input('reload');
  await until(
    (s) => s.window.reloads === 1 && s.running === 1 && s.draft === draft && !s.saving,
    'Ctrl+R during reply',
    8000,
  );
  await shot('reloaded');
  await press('settings');
  await until((s) => s.page === 'Settings' && !s.window.activeChat, 'Open settings');
  await shot('settings');
  const { reveal } = await import('../src/workspace/providers/updates/qa.mjs');
  await reveal({ input, until: async (...args) => { await until(...args); return frame.state; } }, 'reload-window');
  await until(
    (s) => s.controls['reload-window']?.[1] > 50 && s.controls['reload-window'][1] < 710,
    'Background settings',
  );
  await shot('background');
  // This profile refuses Explorer registration. The disabled setting must
  // not write tray.json. The platform tests cover atomic setting changes.
  assert(frame.state.window.tray);
  await press('tray-close');
  assert(!existsSync(join(profile, 'tray.json')));
  await press('reload-window');
  await until(
    (s) =>
      s.page === 'Chats' &&
      s.window.reloads === 2 &&
      s.running === 1 &&
      s.draft === draft &&
      s.window.activeChat,
    'Reload from Settings',
    8000,
  );
  await press('steer');
  await until(
    (s) => !s.running && !s.draft && s.outcome === 'complete' && !s.saving,
    'Steer original stream',
    8000,
  );
  await shot('after-reload');
  const { meta, chats } = saved();
  assert.equal(chats.length, 1);
  assert.equal(meta.appSessions.length, 1);
  assert.equal(meta.appSessions[0].id, session);
  assert.equal(chats[0].id, chat.id);
  assert.equal(chats[0].messages.length, 2);
  assert.equal(chats[0].messages[1].runId, chat.messages[1].runId);
  assert.equal(chats[0].messages[1].steering.length, 1);
  await press('sidebar-width');
  await until((s) => s.sidebarFocus && !s.drag, 'Focus sidebar width', 4200);
  const original = frame.state.sidebarWidth;
  input('right');
  await until((s) => s.sidebarWidth === original + 10, 'Resize focused sidebar', 4200);
  await shutdown();
  assert(!existsSync(join(profile, 'tray.json')));
  writeFileSync(join(profile, 'tray.json'), JSON.stringify({ closeToTray: false }), { flag: 'wx' });
  await start();
  assert.equal(JSON.parse(readFileSync(join(profile, 'tray.json'))).closeToTray, false);
  await until((s) => s.sidebarWidth === original + 10 && !s.window.tray, 'Read device preferences');
  await shot('restarted');
  assert(!JSON.stringify(saved().meta).includes('sidebar-width'));
  console.log(
    'Window handoff, visibility, held reply, draft, reload, steering and preference restoration passed',
  );
}
function saved() {
  const index = JSON.parse(readFileSync(join(profile, 'workspace.json'), 'utf8'));
  assert.equal(index.version, 4);
  return {
    meta: index.rest,
    chats: index.chats.map((c) => JSON.parse(readFileSync(join(profile, 'chats', c.file), 'utf8'))),
  };
}
async function press(key) {
  const find = (controls) =>
    Object.keys(controls).find((i) => (typeof key === 'string' ? i === key : key.test(i)));
  await until((s) => find(s.controls), 'Locate ' + key, 6500);
  const item = find(frame.state.controls);
  if (item.startsWith('flow-')) {
    const { requestButton, revealRequest } = await import('./workflow-journey.mjs');
    if (requestButton(item)) await revealRequest(item, { until, input });
  }
  if (/^(retry-reply|work-|work-history|subagent-|image-)/.test(item)) {
    const [x, y, width, height] = frame.state.controls[item];
    // Allow the list to finish laying out under the pointer before mouse-down.
    input('hover', x + width / 2, y + height / 2);
    await until(s => s.controls[item], 'Hover ' + item);
  }
  const [x, y, width, height] = frame.state.controls[item];
  assert(width > 0 && height > 0);
  await click(x + width / 2, y + height / 2);
}
async function send(text) {
  await press('composer-text');
  await type(text);
  await press('submit');
  await until((s) => !s.draft && s.messages >= 2, 'Send message');
}
async function pairDesktop(relay) {
  await press('connections');
  await press('relay-configure');
  // The application selects the current URL on open. Clicking it again
  // would move the caret and append the fixture address to the default.
  await until(
    (s) => s.panel && s.dialogFocus === 'inside' && s.controls['relay-url'] &&
      s.controls['relay-key'] && s.controls.pair,
    'Workspace sign-in fields have keyboard focus',
  );
  await shot('desktop-pair');
  const fill = async (text) => {
    assert((await desktop.focused(handle)).some((w) => w.window === handle),
      'The hidden GPUI window must own keyboard input');
    assert(await desktop.type(handle, text, 18));
  };
  await fill(relay.origin);
  await press('relay-key');
  await fill(relay.key);
  await press('pair');
  await until((s) => !s.panel && s.page === 'Connections', 'Pair desktop', 10000);
  await press('exit-connections');
  await until((s) => s.page === 'Chats', 'Return from pairing');
}
async function paired() {
  if (process.argv.includes('--alerts') && process.argv.includes('--coordination')) {
    assert(!fixture && dir === join(out, 'workspace'), 'Requires a new disposable profile');
    const { coordination } = await import('./alert-coordination.mjs');
    await coordination({ out, pair: pairDesktop, press, until, shot });
    return;
  }
  const { pwaFixture } = await import('../relay-client/tests/fixture.mjs');
  const { exerciseViewer } = await import('./workspace-web.mjs');
  const groups = process.argv.includes('--sidebar-groups');
  const reader = process.argv.includes('--reading');
  const drawer = process.argv.includes('--drawer');
  const relay = await pwaFixture(groups || reader || drawer ? { answer: 60_000 } : undefined);
  try {
    if (process.argv.includes('--artifact-revisions') && !process.argv.includes('--web-only')) {
      const { artifactRevisions } = await import('./artifact-revisions.mjs');
      await artifactRevisions({
        name: 'desktop', profile, shot, press, send, saved, type, input, embeddedClick,
        state: () => frame.state,
        until: async (...args) => { await until(...args); return frame.state; },
        focused: async () => (await desktop.focused(handle))[0]?.window === handle,
      });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--first-send') && !process.argv.includes('--web-only')) {
      assert(!fixture, 'Requires a fresh disposable workspace');
      const { firstDesktop } = await import('../src/composition/header/first-send.mjs');
      await firstDesktop({ send, until, shot, saved, press, type, input, state: () => frame.state,
        raw: async text => assert(await desktop.type(handle,text,15)) });
      if (process.argv.includes('--native-only')) return;
    }
    if (replyJourney && !process.argv.includes('--web-only')) {
      await replyJourney({
        name: 'desktop', press, saved, input, shot, profile, fileButton, embeddedClick, out,
        raw: async text => assert(await desktop.type(handle, text, 15)),
        type: async text => { await press('composer-text'); await type(text); },
        state: () => frame.state,
        until: async (...args) => { await until(...args); return frame.state; },
      });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--persistent') && !process.argv.includes('--web-only')) {
      const { persistent } = await import('./persistent.mjs');
      await persistent({name:'desktop', profile, press, saved, input, shot, attach: async () => { await pickNativeImage(); await resizeAfterPicker(); },
        send: async text => { await press('composer-text'); await type(text); await press('submit'); },
        state:()=>frame.state, until:async (...args)=>{await until(...args);return frame.state;} });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--takeover') && !process.argv.includes('--web-only')) {
      const { handoff } = await import('./handoff.mjs');
      await handoff({name:'desktop', profile, press, saved, input, shot, send, state:()=>frame.state,
        until:async (...args)=>{await until(...args);return frame.state;} });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--appearance-product') && !process.argv.includes('--web-only')) {
      const { appearanceProduct } = await import('./appearance-product.mjs');
      const { client } = await import('./native-access.mjs');
      await appearanceProduct({
        automation: () => client({ env, profile, out, pid, handle }),
        name: 'desktop', profile, input, press, shot, saved, start, shutdown,
        resize: resizeClient,
        raw: async text => assert(await desktop.type(handle, text, 12)),
        state: () => frame.state,
        until: async (...args) => { await until(...args); return frame.state; },
      });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--instructions') && !process.argv.includes('--web-only')) {
      const { instructions } = await import('./instructions.mjs');
      await instructions({ name: 'desktop', press, saved, input, shot, profile, send,
        state: () => frame.state, raw: text => desktop.type(handle,text,10),
        until: async (...args) => { await until(...args); return frame.state; } });
      if (process.argv.includes('--native-only')) return;
    }
    if (portability && !process.argv.includes('--web-only')) {
      const { nativeData } = await import('../src/portability/qa.mjs');
      await nativeData({ profile, press, until, saved, shot, input, state: () => frame.state });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--prose')) {
      await send('[prose]');
      await until(
        (s) => s.outcome === 'complete' && !s.saving && s.controls['copy-code'],
        'Selectable reply with code actions',
      );
      assert(!frame.state.controls['run-code'], 'QA profile must not open an external console');
      await shot('prose');
      const body = saved().chats[0].messages[1].blocks.find((block) => block.type === 'markdown');
      assert(body?.text.includes("Write-Output $city"));
    }
    if (process.argv.includes('--account-credits')) {
      assert(!fixture && dir === join(out, 'workspace'), 'Requires a fresh disposable account');
      if (!process.argv.includes('--web-only')) {
        const { accountCredits } = await import('./account-credits.mjs');
        await accountCredits({name:'desktop',profile,press,shot,input,type,send,saved,state:()=>frame.state,
          until:async (...args)=>{await until(...args);return frame.state;}});
        if (process.argv.includes('--native-only')) return;
      }
    }
    if (process.argv.includes('--usage')) {
      const { nativeUsage } = await import('./usage.mjs');
      await nativeUsage({ profile, press, until, send, shot, saved, input });
      if (process.argv.includes('--native-only')) return;
    }
    if(process.argv.includes('--screens')){
      const {screens}=await import('./screens.mjs');
      await screens({press,until,shot,state:()=>frame.state,send,hide:async()=>{
        await until(s=>!s.viewer.visible && !s.viewer.modal,'Close screen');
        const deadline=Date.now()+5000;
        while((await desktop.children(handle)).some(w=>w.visible && w.class==='WRY_WEBVIEW')){
          assert(Date.now()<deadline,'Screen still captures input');
          await pause(25);
        }
      }});
    }
    if(sample) {
      const {reports}=await import(sample.receipts ? './receipts.mjs' : './reports.mjs');
      await reports({sample,until,press,state:()=>frame.state,click,input,shot});
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--large-diff')) {
      const { patches } = await import('./patches.mjs');
      await patches({
        press, shot, saved, input, send, state: () => frame.state,
        until: async (...args) => { await until(...args); return frame.state; },
      });
      if (process.argv.includes('--native-only')) return;
    }
    if(process.argv.includes('--history')){
      const {seedHistory,history}=await import('./history.mjs');
      await seedHistory({press,until,send,saved});
      await history({press,until,shot,state:()=>frame.state,saved,input});
    }
    if (process.argv.includes('--titles') && !process.argv.includes('--web-only')) {
      const {titles, interruptedTitle}=await import('./titles.mjs');
      if (process.argv.includes('--interrupted-title')) {
        assert(process.argv.includes('--native-only'), 'The interruption test requires a local window');
        await interruptedTitle({ profile, until, interrupt, start, saved, send, shot, press });
        return;
      }
      await titles({name:'desktop', press, until, saved, send, shot,
        state:()=>frame.state, type:text=>desktop.type(handle,text,18)});
      if (process.argv.includes('--native-only')) return;
    }
    if (balance && !process.argv.includes('--web-only')) {
      const { runBalance } = await import('../src/workspace/balancing/qa/journey.mjs');
      await runBalance({ fixture: balance, press, shot, saved, type, input,
        state: () => frame.state,
        until: async (...args) => { await until(...args); return frame.state; } });
      if (process.argv.includes('--native-only')) return;
    }
    if (about && !process.argv.includes('--web-only')) {
      const { changelog } = await import('../src/workspace/app_updates/qa.mjs');
      await changelog({ press, shot, input, until: async (...args) => { await until(...args); return frame.state; } });
      if (process.argv.includes('--native-only')) return;
    }
    if (inventory) {
      const { nativeInventory } = await import('../src/workspace/providers/qa.mjs');
      await nativeInventory({ press, shot, saved, input, profile, start, shutdown, state: () => frame.state,
        until: async (...args) => { await until(...args); return frame.state; } });
      if (process.argv.includes('--native-only')) return;
    }
    if (fileLinks) {
      await fileLinks.exercise({
        press, shot, saved, send, input, profile, start, shutdown, state: () => frame.state,
        until: async (...args) => { await until(...args); return frame.state; },
      });
      return;
    }
    if (terminalLogin) {
      await terminalLogin.exercise({
        press, shot, saved, send, input, profile, start, shutdown, state: () => frame.state,
        until: async (...args) => { await until(...args); return frame.state; },
        type: (text) => desktop.type(handle, text, 18),
      });
      return;
    }
    if (fleet && !process.argv.includes('--web-only')) {
      await fleet.manageFleet({
        press, shot, saved, input, profile, start, shutdown, state: () => frame.state,
        until: async (...args) => { await until(...args); return frame.state; },
        type: (text) => desktop.type(handle, text, 18),
      });
      if (process.argv.includes('--native-only')) return;
    }
    const accounts = process.argv.includes('--accounts') && await import('./accounts.mjs');
    const session = accounts && {
      press, shot, saved, input, send, profile, state: () => frame.state,
      until: async (...args) => { await until(...args); return frame.state; },
      type: (text) => desktop.type(handle, text, 18),
    };
    if (accounts && !process.argv.includes('--web-only')) {
      await accounts.switchAccount(session);
      await accounts.exerciseAccounts(session);
      if (process.argv.includes('--native-only')) return accounts.unlinkAccount(session);
    }
    if (process.argv.includes('--contexts')) {
      await send('[context]');
      await until(s=>s.outcome==='complete' && !s.saving && !s.running,'Record native prompt');
      if (!process.argv.includes('--web-only')) {
        const { productContexts }=await import('./contexts.mjs');
        await productContexts({
          out, press, shot, saved, input, state:()=>frame.state,
          until:async (...args)=>{ await until(...args); return frame.state; },
          type:text=>desktop.type(handle,text,18),
        });
        if (process.argv.includes('--native-only')) return;
      }
    }
    if (process.argv.includes('--composition') && !process.argv.includes('--web-only')) {
      const { nativeComposer } = await import('../src/composition/journey.mjs');
      await nativeComposer({
        until, press, type, raw: (text) => desktop.type(handle, text, 18),
        state: () => frame.state, input, shot, saved, send,
      });
      if (process.argv.includes('--native-only')) return;
    }
    if(process.argv.includes('--folders')&&!process.argv.includes('--web-only')){
      const {nativeProjects}=await import('../src/composition/header/journey.mjs');
      await nativeProjects({until,press,raw:(text)=>desktop.type(handle,text,18),state:()=>frame.state,input,shot,saved,send});
      if(process.argv.includes('--native-only'))return;
    }
    let navigation;
    if (process.argv.includes('--navigation')) {
      const { nativeNavigation }=await import('./navigation.mjs');
      navigation=await nativeNavigation({send,press,until,input,shot,saved,state:()=>frame.state});
    }
    if (process.argv.includes('--sync-recovery') || process.argv.includes('--relay-lifecycle')) {
      await send('Conversation before settings changes');
      await until(s => s.outcome === 'complete' && !s.saving, 'Synthetic chat for backup');
    }
    if (process.argv.includes('--paired-limits')) {
      const { seedPairedLimits } = await import('./limits.mjs');
      await seedPairedLimits({ profile, send, press, until, saved, shutdown, start });
    }
    if (process.argv.includes('--viewer-handoff') || process.argv.includes('--legacy-images')) {
      const { beforeTransfer } = await import('../src/administration/qa/transfer.mjs');
      await beforeTransfer({ press, send, until });
    }
    if (process.argv.includes('--chat-collisions')) {
      const { prepareCollisions } = await import('../src/administration/qa/collisions.mjs');
      await prepareCollisions({ press, send, until, saved });
    }
    if (process.argv.includes('--viewer-drafts')) {
      await send('Recover these drafts');
      await until(s => s.outcome === 'complete' && !s.saving, 'Start a chat for draft recovery');
    }
    if (process.argv.includes('--relay-versions')) {
      const { prepareVersions } = await import('../src/administration/qa/versions.mjs');
      await prepareVersions({ relay, press, send, attachments, until });
    }
    await pairDesktop(relay);
    if (process.argv.includes('--published-pages') && !process.argv.includes('--web-only')) {
      const { relayArtifacts } = await import('./artifact-relay.mjs');
      await relayArtifacts({ name:'desktop', relay, profile, press, shot, input,
        state: () => frame.state,
        until: async (...args) => { await until(...args); return frame.state; },
      });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--device-preferences')) {
      assert(!fixture && !historyData && dir === join(out, 'workspace'),
        'Requires a new isolated device fixture');
      const { devicePreferences } = await import('./device-preferences.mjs');
      await devicePreferences({
        name: 'windows', profile, out, relay, press, shot, input, saved, send, start, shutdown,
        resize: resizeClient,
        state: () => frame.state,
        until: async (...args) => { await until(...args); return frame.state; },
        raw: async (text) => assert(await desktop.type(handle, text, 12)),
      });
      return;
    }
    if (process.argv.includes('--sidebar-keys')) {
      assert(!fixture && !historyData && dir === join(out, 'workspace'),
        'Requires a new isolated sidebar fixture');
      if (!process.argv.includes('--web-only')) {
        const { nativeKeys } = await import('../src/workspace/sidebar/keys.mjs');
        await nativeKeys({ env, profile, out, pid, handle, relay, press, type, input, shot,
          raw: (text) => desktop.type(handle, text, 12),
          state: () => frame.state,
          focused: async () => (await desktop.focused(handle)).some(w => w.window === handle),
          until: async (...args) => { await until(...args); return frame.state; } });
      }
      if (!process.argv.includes('--native-only'))
        await exerciseViewer({ relay, out, until, press, send, saved, shot });
      return;
    }
    if (process.argv.includes('--interruptions')) {
      const { interruptions } = await import('./unclaimed.mjs');
      await interruptions({ relay, profile, send, type, press, until, saved, shot,
        interrupt, start, pair: pairDesktop, shutdown });
      return;
    }
    if (process.argv.includes('--unclaimed') && !process.argv.includes('--web-only')) {
      const { detached } = await import('./unclaimed.mjs');
      await detached({ relay, press, send, until, shot, saved });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--compaction') && !process.argv.includes('--web-only')) {
      const { compaction } = await import('./compaction.mjs');
      await compaction({ relay, name: 'desktop', press, saved, input, shot, profile, send,
        typeDraft: async text => { await press('composer-text'); await type(text); },
        state: () => frame.state, raw: text => desktop.type(handle,text,10),
        until: async (...args) => { await until(...args); return frame.state; } });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--idle-compact')) {
      assert(!fixture, 'Requires an isolated workspace');
      const { idleCompaction } = await import('./compaction.mjs');
      await idleCompaction({ relay, press, saved, input, shot, profile, send, state: () => frame.state,
        raw: text => desktop.type(handle,text,10),
        until: async (...args) => { await until(...args); return frame.state; } });
      return;
    }
    if (process.argv.includes('--viewer-drafts') && !process.argv.includes('--web-only')) {
      const { nativeDrafts } = await import('../src/administration/qa/draft-journey.mjs');
      await nativeDrafts({ relay, press, saved, input, type, profile, until,
        show: command => desktop.show(handle, command), focus: () => desktop.activate(handle) });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--chat-collisions') && !process.argv.includes('--web-only')) {
      const { collision } = await import('../src/administration/qa/collisions.mjs');
      await collision({ relay, name: 'desktop', press, saved, input, shot, raw: text => desktop.type(handle, text, 16),
        until: async (...args) => { await until(...args); return frame.state; } });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--relay-versions') && !process.argv.includes('--web-only')) {
      const { desktopVersions } = await import('../src/administration/qa/versions.mjs');
      await desktopVersions({ relay, press, saved, shot, until });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--relay-lifecycle') && !process.argv.includes('--web-only')) {
      const { desktopLifecycle } = await import('../src/administration/qa/lifecycle.mjs');
      await desktopLifecycle({
        relay, press, saved, shot, raw: text => desktop.type(handle, text, 12),
        until: async (...args) => { await until(...args); return frame.state; },
      });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--sync-recovery') && !process.argv.includes('--web-only')) {
      const { recoverSettings } = await import('../src/administration/qa/recovery.mjs');
      await recoverSettings({ relay, press, shot, input, profile, saved, state: () => frame.state,
        type: text => desktop.type(handle,text,18),
        until: async (...args) => { await until(...args); return frame.state; } });
      if (process.argv.includes('--native-only')) return;
    }
    if (process.argv.includes('--administration') && !process.argv.includes('--web-only')) {
      const { administration } = await import('../src/administration/qa/journey.mjs');
      await administration({ relay, press, shot, input, state: () => frame.state,
        raw: text => desktop.type(handle,text,18),
        until: async (...args) => { await until(...args); return frame.state; } });
      if (process.argv.includes('--native-only')) return;
    }
    if (drawer) {
      const { seedDrawer } = await import('../src/workspace/sidebar/swipe.mjs');
      const data = await seedDrawer(relay, profile);
      for (const width of [761, 320, 390, 650, 651, 760]) {
        await exerciseViewer({ relay, out, drawer: { ...data, width } });
      }
    } else if (reader) {
      const { seedReading, reading } = await import('../src/scroll/journey.mjs');
      const fixture = await seedReading(relay);
      if (!process.argv.includes('--web-only')) {
        await reading({
          fixture, name: 'desktop', press, input, shot, send,
          until: async (...args) => { await until(...args); return frame.state; },
        });
      }
      if (!process.argv.includes('--native-only')) {
        await exerciseViewer({ relay, out, until, press, send, saved, shot, reading: fixture });
      }
    } else if (groups) {
      const { nativeGroups } = await import('../src/workspace/sidebar/groups.mjs');
      const fixture = await nativeGroups({
        service: relay, press, input, shot, saved, click, capture: name => readFileSync(join(out, name + '.png')),
        type: (value) => desktop.type(handle, value, 18),
        until: async (...args) => { await until(...args); return frame.state; },
      });
      if (!process.argv.includes('--native-only')) {
        await exerciseViewer({ relay, out, until, press, send, saved, shot, groups: fixture });
      }
    } else if (process.argv.includes('--sidebar')) {
      const { nativeSidebar } = await import('../src/workspace/sidebar/journey.mjs');
      await nativeSidebar({
        press, send, saved, shot, input, state: () => frame.state,
        type: (value) => desktop.type(handle, value, 18),
        until: async (...args) => { await until(...args); return frame.state; },
        viewers: async (sidebar) => {
          if (!process.argv.includes('--native-only')) {
            await exerciseViewer({ relay, out, until, press, send, saved, shot, sidebar });
          }
        },
      });
    } else if (process.argv.includes('--workflow-dynamic')) {
      const { dynamic } = await import('./workflow-chat.mjs');
      await dynamic({ relay, out, until, press, send, saved, shot });
    } else if (process.argv.includes('--workflow-worker')) {
      const { worker } = await import('./workflow-chat.mjs');
      await worker({
        relay, out, until, press, saved, shot, input, profile,
        enter: async (x, y, text) => {
          await click(x, y);
          assert(await desktop.type(handle, text, 18));
        },
      });
    } else if (process.argv.includes('--workflow')) {
      const { exerciseWorkflows } = await import('./workflow-journey.mjs');
      await exerciseWorkflows({ relay, out, until, press, shot });
    } else await exerciseViewer({ relay, out, profile, until, press, type, send, saved, shot, navigation, sample, historyData, project, balance });
    if (accounts && !process.argv.includes('--web-only')) await accounts.unlinkAccount(session);
  } finally {
    await relay.close();
  }
}
async function embeddedClick(x, y) {
  const {window, state: {scale,width}} = frame;
  const point = [
    Math.round(window.x + (window.width - width * scale) / 2 + x*scale),
    Math.round(window.y + y*scale),
  ];
  const hits = await desktop.hit(...point);
  assert(hits.some((t) => t.window === handle) && hits[0].window !== handle);
  await desktop.click(...point);
}
async function fileButton(action = "Close") {
  await until(
    (s) =>
      s.viewer.files &&
      s.viewer.loaded &&
      !s.controls['document-close'] &&
      s.viewer.frames.length === 1,
    'Embedded toolbar',
  );
  const [[x, y, width, height]] = frame.state.viewer.frames;
  const phone = width <= 640;
  const center = phone
    ? { Close: width - 26, Next: width - 68, Previous: width - 110 }
    : { Close: width - 30, Next: width - 40, Previous: 40 };
  assert(center[action] > 0);
  const dy = phone ? 26 : action === 'Close' ? 30 : height / 2;
  await embeddedClick(x + center[action], y + dy);
}
async function content() {
  const hidden = async () => {
    await until((s) => !s.viewer.files && !s.viewer.modal &&
      s.viewer.visible === s.viewer.cards.length, 'Dismiss viewer');
    const cards = frame.state.viewer.cards;
    // Native children are owned by a separate STA. The GPUI probe reports
    // its latest placement request, so confirm actual disposal independently.
    const end = Date.now() + 5000;
    while ((await desktop.children(handle)).filter((w) => w.visible && w.class === 'WRY_WEBVIEW').length !== cards.length) {
      assert(Date.now() < end, 'Closed viewer still intercepts input');
      await pause(20);
    }
  };
  const loaded = async (modal = false) => {
    await until(
      (s) =>
        (s.viewer.modal === modal && s.viewer.loaded === 1 && !s.viewer.errors) || s.viewer.errors,
      'Load a single document',
      45000,
    );
    assert.equal(frame.state.viewer.errors, 0, 'Unexpected embedded document error');
    const [[x, y, width, height]] = frame.state.viewer.frames;
    assert(width > 100 && height > 10 && x >= 0 && y >= 0);
    assert(
      x + width <= Math.ceil(frame.state.width) && y + height <= Math.ceil(frame.state.height),
    );
    return [x, y, width, height];
  };
  const next = async () => {
    await press('nav-add');
    await until(
      (s) => !s.messages && !s.draft && !s.viewer.visible,
      'Fresh chat clears the renderer',
    );
  };
  async function tool(name, field) {
    await send('[' + name + ']');
    await until(
      (s) => !s.saving && !s.running && s.messages === 2 && s.outcome !== 'running',
      'Complete ' + name,
    );
    assert.equal(frame.state.outcome, 'complete', name);
    const chat = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === '[' + name + ']');
    assert.equal(chat.messages[1][field]?.length, 1, field);
    return chat;
  }
  const atlas = await tool('artifact', 'artifacts');
  const original = await loaded();
  assert(frame.state.viewer.docked);
  const { checkCards, resizeCards } = await import('../src/scroll/dock.mjs');
  checkCards(frame.state);
  await shot('artifact-beside');
  const downloads = join(profile, 'exports');
  const exports = () =>
    existsSync(downloads)
      ? readdirSync(downloads).filter((f) => /^agent-studio-Atlas-[a-f0-9-]+\.html$/.test(f))
      : [];
  const source = atlas.messages[1].artifacts[0].source;
  for (let i = 1; i <= 2; i++) {
    await press('document-download');
    await until(() => exports().length === i, 'Save a unique artifact copy');
    assert(exports().every((f) => readFileSync(join(downloads, f), 'utf8') === source));
  }
  const [x, y, width, height] = original;
  const px = Math.round(
    frame.window.x +
      (frame.window.width - frame.state.width * frame.state.scale) / 2 +
      (x + width / 2) * frame.state.scale,
  );
  const py = Math.round(frame.window.y + (y + height / 2) * frame.state.scale);
  const hosts = await desktop.hit(px, py);
  assert(
    hosts.some((item) => item.window !== handle),
    'Expected a WebView inside this frame',
  );
  const { PNG } = createRequire(import.meta.url)('playwright-core/lib/utilsBundle');
  async function placeWidth(name) {
    const path = join(out, name + '.png');
    await desktop.picture(hosts[0].window, path);
    const image = PNG.sync.read(readFileSync(path));
    const scale = frame.state.scale;
    // Measure the ink extent of the sample paragraph only, outside the
    // title and the button. The click shortens "Portugal" to "Brasil".
    let right = 0;
    for (let dy = Math.round(91 * scale); dy < Math.round(121 * scale); dy++) {
      for (let dx = Math.round(30 * scale); dx < Math.round(130 * scale); dx++) {
        if (image.data[4 * (dy * image.width + dx)] > 155) right = Math.max(right, dx);
      }
    }
    return right / scale;
  }
  const before = await placeWidth('artifact-child');
  assert(before > 86, 'Expected Portugal in the preview');
  const target = await desktop.click(
    Math.round(px + (77 - width / 2) * frame.state.scale),
    Math.round(py + (150 - height / 2) * frame.state.scale),
  );
  assert.equal(target.window, hosts[0].window);
  let after = before;
  for (let i = 0; i < 24 && after === before; i++) {
    await pause(50);
    after = await placeWidth('artifact-interacted');
  }
  assert(after > 58 && after < before - 10, 'Preview did not respond to pointer input');
  await press('document-source');
  await until((s) => s.viewer.source && s.viewer.sourceView?.rows && !s.viewer.visible, 'Show isolated source');
  await shot('artifact-source');
  await press('document-preview');
  await loaded();
  await pause(150);
  assert.equal(await placeWidth('artifact-resumed'), after);
  await press('resize-document');
  await until((s) => !s.drag, 'Focus the document resize handle');
  input('left');
  await until((s) => s.viewer.width && s.viewer.frames[0]?.[2] > width, 'Resize to the left');
  await resizeCards({
    state: () => frame.state, input, until, shot,
    image: (name) => PNG.sync.read(readFileSync(join(out, name + '.png'))),
  });
  const preferred = frame.state.viewer.width;
  assert(!JSON.stringify(saved().meta).includes('artifact-panel-width'));
  await press('document-mode');
  const large = await loaded(true);
  assert(large[2] > width);
  await shot('artifact-modal');
  await press('document-mode');
  assert((await loaded())[2] > width);
  assert.equal(frame.state.viewer.width, preferred);
  await press('document-reload');
  await pause(350);
  await loaded();
  await next();
  await press('open-' + atlas.id);
  await loaded();
  await press('document-close');
  await hidden();
  await press(/^open-page-/);
  await loaded(true);
  await press('document-close');
  await hidden();
  await next();
  const focus = await desktop.focused(handle);
  assert.equal(focus[0]?.window, handle, 'Typing returns to GPUI after interacting with the page');
  const visual = await tool('visual', 'visualizations');
  assert.equal(visual.messages[1].visualizations[0].revision, 2);
  await loaded();
  await shot('visual-inline');
  await press(/^visual-expand-/);
  await loaded(true);
  await press('document-close');
  await loaded();
  for (const name of ['files', 'compare', 'models', 'screen']) {
    await next();
    const chat = await tool(
      name,
      name === 'screen' ? 'screens' : name === 'files' ? 'extraSentFiles' : 'sentFiles',
    );
    const file = target => reachFile({
      input, until: async (...args) => { await until(...args); return frame.state; },
    }, target);
    if (name === 'screen') await press(screenCard);
    else if (name === 'files') {
      const control = await file(/^open-files-.*-0$/);
      await shot('sent-files');
      checkTinyImage(readFileSync(join(out, 'sent-files.png')), frame.state, control, frame.state.scale);
      await press(control);
    } else {
      await loaded(false);
      assert.equal(frame.state.viewer.cards.length, 1);
      await shot(name + '-card');
      const [x, y, width, height] = frame.state.viewer.cards[0].bounds;
      await embeddedClick(x + width - 13, y + height - 12);
    }
    await loaded(true);
    await shot(name);
    if (name === 'screen') await press('document-close');
    else await fileButton();
    await hidden();
    if (name === 'files') {
      const files = chat.messages[1].extraSentFiles[0].files;
      assert.equal(files.length, 4);
      for (let i = 1; i < files.length; i++) {
        await press(await file(new RegExp('^open-files-.*-' + i + '$')));
        await loaded(true);
        await shot('file-' + i);
        await fileButton();
        await hidden();
      }
    }
  }
  console.log(
    'Native document panels, revisioned visual, file sets, comparisons and screen passed',
  );
}
async function plans() {
  const plan = async () => {
    if (!frame.state.plan) {
      await press('plan-mode');
      await press('mode-plan');
    }
    await until((s) => s.plan && !s.saving, 'Select Plan mode');
  };
  const next = async () => {
    await press('nav-add');
    await until((s) => !s.messages && !s.draft, 'New chat');
  };
  const prompt = (text) => saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === text);
  await plan();
  await send('[plan]');
  await until(
    (s) => !s.running && s.controls['implement-plan'] && !s.saving && s.messages === 2,
    'Review a finished proposal',
  );
  const proposal = prompt('[plan]').messages[1].proposedPlans[0];
  assert(proposal.complete);
  assert.equal(
    proposal.text,
    '# Review changes\n\n1. Inspect the saved draft.\n2. Verify the result.',
  );
  const draft = 'Keep this draft';
  await click(603, 593);
  await type(draft);
  await shot('proposal');
  await press('implement-plan');
  await until(
    (s) => s.messages === 4 && !s.plan && s.outcome === 'complete' && !s.saving,
    'Implement in Build mode',
  );
  assert(!frame.state.controls['implement-plan']);
  assert.equal(frame.state.draft, draft.length);
  const chat = prompt('[plan]');
  assert(chat.messages[1].settings.planMode && !chat.messages[3].settings.planMode);
  assert.equal(chat.messages[2].blocks[0].text, 'Please implement the plan.');
  await shot('implementation');
  await next();
  await plan();
  await send('[partial-plan]');
  await until(
    (s) => !s.running && s.outcome === 'error' && !s.saving,
    'Incomplete plan failed without an implementation action',
  );
  assert(!frame.state.controls['implement-plan']);
  assert.equal(prompt('[partial-plan]').messages[1].proposedPlans[0].complete, false);
  await shot('partial');
  const { fleet } = saved().meta;
  const account = fleet.accounts.find((a) => a.provider === 'claude');
  const connection = fleet.connections.find((c) => c.accountId === account.id);
  for (const decision of ['Approve', 'Decline', 'Stop']) {
    await next();
    if (frame.state.provider !== 'claude') {
      await press('location-2');
      await press('agent-' + connection.id);
    }
    await until((s) => s.provider === 'claude' && !s.panel && s.models > 0, 'Use Claude');
    await plan();
    const request = '[approval] ' + decision;
    await send(request);
    await until(
      (s) => s.questions === 1 && s.controls['interview-yes'] && s.controls['interview-no'],
      'Claude requests approval',
    );
    await shot('review-' + decision);
    await press(
      decision === 'Stop' ? 'submit' : decision === 'Approve' ? 'interview-yes' : 'interview-no',
    );
    await until(
      (s) =>
        !s.running && s.outcome === (decision === 'Stop' ? 'cancelled' : 'complete') && !s.saving,
      'Settle ' + decision,
    );
    assert(!frame.state.controls['interview-yes'] && !frame.state.controls['interview-no']);
    const reply = prompt(request).messages[1];
    const receipt = reply.questions[0];
    assert.equal(receipt.planApproval.action, 'exit');
    if (decision === 'Stop') assert.equal(receipt.status, 'cancelled');
    else {
      assert.equal(receipt.status, 'answered');
      assert.deepEqual(receipt.response.answers, [{ id: 'approval', values: [decision] }]);
      const expected =
        decision === 'Approve' ? 'Plan approved.' : 'What should change in the plan?';
      assert(reply.blocks.some((b) => b.type === 'markdown' && b.text === expected));
    }
    await shot('plan-' + decision);
  }
}

async function forms() {
  const awayAndBack = async (id) => {
    await press('nav-add');
    await until((s) => !s.messages && !s.draft, 'Leave the unanswered chat');
    await press('open-' + id);
    await until((s) => s.messages && s.running, 'Return while waiting for input');
  };
  await send('[question]');
  await until((s) => s.questions === 1 && s.controls['answer-0'] && !s.saving, 'Receive request');
  const id = saved().chats[0].id;
  await press('answer-0');
  await awayAndBack(id);
  await shot('question-recalled');
  await press('submit-answers');
  await until(
    (s) => !s.panel && !s.running && s.messages === 2 && s.outcome === 'complete' && !s.saving,
    'Return original answer after changing chat',
  );
  const receipt = saved().chats[0].messages[1].questions[0];
  assert.equal(receipt.status, 'answered');
  assert.deepEqual(receipt.response.answers, [{ id: 'paint', values: ['Blue'] }]);
  assert(!frame.state.controls['submit-answers']);
  await send('[form]');
  await until((s) => s.controls['interview-field-0'] && !s.saving, 'Read the private form');
  await press('interview-accept');
  await shot('required-field');
  const [x, y, width, height] = frame.state.controls['interview-field-0'];
  await click(x + width / 2, y + height - 15);
  assert(await desktop.type(handle, 'Horizon', 18));
  await awayAndBack(id);
  await until((s) => s.controls['interview-field-0'], 'Return to form');
  await shot('form-recalled');
  assert.equal(frame.state.draft, 0);
  await press('interview-accept');
  await until(
    (s) => !s.running && s.messages === 4 && s.outcome === 'complete' && !s.saving,
    'Accept form after returning to chat',
  );
  await shot('resolved-form');
  const result = saved();
  assert.equal(result.chats[0].messages[3].elicitations[0].status, 'accepted');
  assert(!/Horizon|Enter a project|requestedSchema/.test(JSON.stringify(result)));
}

async function pickNativeImage() {
  // Drive only this synthetic GPUI process and its own Windows common dialog.
  // No keys, clipboard, screenshots or listings from other windows.
  const data = readFileSync(resolve(top, '../static/icons/icon-192.png'));
  const file = join(out, 'test-192.png');
  writeFileSync(file, data);
  await press('attach-image');
  let dialog, edit, accept;
  const deadline = Date.now() + 12000;
  while (Date.now() < deadline) {
    await pause(150);
    dialog = (await desktop.windows(pid)).find(
      (w) => w.visible && w.class === '#32770' && w.window !== handle,
    );
    if (!dialog) continue;
    const items = (await desktop.children(dialog.window)).filter((c) => c.visible);
    accept = items.find(
      (c) =>
        c.class === 'Button' && /^(Open|Abrir|Attach images)$/.test(c.title.replaceAll('&', '')),
    );
    edit = items
      .filter((c) => c.class === 'Edit' && c.y > dialog.y + dialog.height / 2)
      .sort((a, b) => b.y - a.y)[0];
    if (accept && edit) break;
  }
  assert(
    dialog && edit && accept,
    'The native dialog should have a file name edit and Open action.',
  );
  execFileSync(
    join(env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
    [
      '-NoProfile',
      '-NonInteractive',
      '-File',
      join(top, 'qa/dialog.ps1'),
      '-Parent',
      String(process.pid),
      '-Application',
      String(pid),
      '-Dialog',
      String(dialog.window),
      '-Field',
      String(edit.window),
      '-Button',
      String(accept.window),
      '-File',
      file,
    ],
    { windowsHide: true, stdio: ['ignore', 'pipe', 'inherit'] },
  );

  await until(
    (s) => s.attachments === 1 && !s.uploads && s.pictures === 1,
    'Attach the selected native image',
  );
  // BM_CLICK does not reactivate the owner like a foreground mouse click.
  await desktop.activate(handle);
  assert(!(await desktop.windows(pid)).some((w) => w.visible && w.window === dialog.window));
  return data;
}

async function resizeAfterPicker() {
  const {
    window: win,
    state: { scale, width },
  } = frame;
  // The hidden desktop can have an unrelated shell dialog at screen center.
  // Stay within the top-left of this desktop and require a clear target.
  assert(
    await desktop.place(handle, 0, 0, Math.round(win.width + (920 - width) * scale), win.height),
  );
  await until(
    (s) => Math.abs(s.width - 920) < 1 && s.controls.submit?.[0] < 920,
    'Resize before sending',
  );
}

async function attachments() {
  const data = await pickNativeImage();
  const hash = createHash('sha256').update(data).digest('hex');
  assert(!existsSync(join(profile, 'images', hash)), 'An unsent image must stay in memory');
  await shot('attached');
  if (process.argv.includes('--composition')) {
    const { nativeImageDraft } = await import('../src/composition/journey.mjs');
    await nativeImageDraft({ until, state: () => frame.state, press, type, input, shot });
    assert(!existsSync(join(profile, 'images', hash)), 'Draft switch must keep images in memory');
  }
  await press('preview-0');
  await until((s) => s.preview, 'Preview attachment');
  await shot('preview');
  await press('close-picture');
  await until((s) => !s.preview, 'Dismiss native preview');
  await resizeAfterPicker();
  await press('submit');
  await until(
    (s) => !s.draft && !s.attachments && !s.saving && s.outcome === 'complete',
    'Native image-only send',
  );
  const item = saved().chats[0].messages[0].images[0];
  assert.deepEqual(item, {
    id: item.id,
    hash,
    bytes: data.length,
    name: 'test-192.png',
    mediaType: 'image/png',
  });
  assert.deepEqual(readFileSync(join(profile, 'images', hash)), data);
  await shot('image-reply');
  console.log('Native image picker, preview and original file round trip passed');
}
try {
  await start();
  await shot('welcome');
  if (process.argv.includes('--start') || process.argv.includes('--window')) await secondInstance();
  if (storage) {
    await storage.exercise({ profile, press, until, saved, shot, input, type, start, shutdown, paired,
      raw: text => desktop.type(handle, text, 18),
      state: () => frame.state });
  } else if (recovery) {
    await recovery.journey({ profile, cli, press, shot, input, start, shutdown, saved, send, type, secondInstance,
      env, out, pid, handle,
      state: () => frame.state, window: () => frame.window,
      until: async (...args) => { await until(...args); return frame.state; },
      activate: () => desktop.activate(handle), restore: () => desktop.show(handle, 9),
      place: (x, y, width, height) => desktop.place(handle, x, y, width, height),
      current: async () => (await desktop.windows(pid)).find(w => w.window === handle),
    });
  } else if (appUpdates) {
    await appUpdates.journey({ profile, press, shot, input, start, shutdown, waitClosed, saved, send, type,
      raw: text => desktop.type(handle, text, 18),
      until: async (...args) => { await until(...args); return frame.state; } });
  } else if (cliUpdates) {
    await cliUpdates.journey({ cli, profile, press, shot, input, start, shutdown,
      until: async (...args) => { await until(...args); return frame.state; } });
  } else if (repositoryCase) {
    const tests = await import('./repositories.mjs');
    const driver = {
      profile, project, saved, shot, type, input, press, key: input,
      state: () => frame.state, raw: text => desktop.type(handle, text, 18),
      until: async (test, label, ms = 12000) => {
        await until(test, label, ms);
        return frame.state;
      },
    };
    if (['checkout','busy'].includes(repositoryCase)) await tests[repositoryCase](driver);
    else {
      await tests.comparison(driver, repositoryCase);
      if (repositoryCase === 'viewer') await paired();
    }
  } else if (checkCapacity) {
    const { capacity } = await import('./capacity.mjs');
    await capacity({ profile, state: () => frame.state, press, until, type, input, shot });
  } else if (revision) {
    const {revision: exercise} = await import('./revisions.mjs');
    const narrow = process.argv.includes('--narrow') ? async () => {
      const {window, state:{width,height,scale}} = frame;
      assert(await desktop.place(handle, 0, 0,
        Math.round(window.width + (690 - width) * scale),
        Math.round(window.height + (530 - height) * scale)));
      await until(s => Math.abs(s.width - 690) < 1 && Math.abs(s.height - 530) < 1, 'Minimum desktop');
    } : undefined;
    await exercise(revision,historyData,{profile, state:()=>frame.state, saved, press, until, shot, type, input, narrow});
  } else if (process.argv.includes('--accessibility')) {
    assert(!fixture && !historyData, 'Requires a new synthetic workspace');
    const { nativeAccess } = await import('./native-access.mjs');
    await nativeAccess({ env, profile, out, pid, handle, input, shot, press, until,
      raw: text => desktop.type(handle, text, 18),
      focused: async () => (await desktop.focused(handle)).some(w => w.window === handle),
      state: () => frame.state });
  } else if (process.argv.includes('--window')) {
    await windowJourney();
  } else if (process.argv.includes('--workflow-chat')) {
    const { chats } = await import('./workflow-chat.mjs');
    await chats({
      input,
      until,
      press,
      send,
      saved,
      shot,
      restart: async () => {
        await shutdown();
        await start();
      },
    });
  } else if (process.argv.includes('--content')) {
    await content();
  } else if (process.argv.includes('--plans')) {
    await plans();
  } else if (process.argv.includes('--limit-switch')) {
    assert(!fixture, 'Requires a fresh profile');
    const { delayedLimit } = await import('./limit-switch.mjs');
    await delayedLimit({ profile, shot, send, press, type, start, shutdown, saved, until });
  } else if (process.argv.includes('--limits')) {
    assert(!fixture, 'Requires a fresh profile');
    const { limits } = await import('./limits.mjs');
    await limits({ profile, shot, send, press, type, start, shutdown, saved, until });
  } else if (process.argv.includes('--forms')) {
    await forms();
  } else if (process.argv.includes('--images')) {
    await attachments();
  } else if (
    balance || viewerRevisions || process.argv.includes('--administration') || process.argv.includes('--sync-recovery') ||
    process.argv.includes('--relay-lifecycle') ||
    process.argv.includes('--remote-controls') ||
    process.argv.includes('--relay-jobs') ||
    process.argv.includes('--relay-versions') ||
    process.argv.includes('--instructions') || process.argv.includes('--compaction') ||
    process.argv.includes('--idle-compact') || process.argv.includes('--queue') || process.argv.includes('--takeover') ||
    process.argv.includes('--persistent') || replyJourney || process.argv.includes('--unclaimed') ||
    process.argv.includes('--interruptions') ||
    process.argv.includes('--viewer-handoff') ||
    process.argv.includes('--legacy-images') ||
    process.argv.includes('--chat-collisions') ||
    process.argv.includes('--viewer-drafts') ||
    process.argv.includes('--first-send') ||
    process.argv.includes('--folders') ||
    process.argv.includes('--composition') ||
    process.argv.includes('--contexts') ||
    process.argv.includes('--titles') ||
    process.argv.includes('--accounts') ||
    inventory || fileLinks || terminalLogin || fleet || about ||
    portability ||
    process.argv.includes('--large-diff') ||
    process.argv.includes('--history') ||
    process.argv.includes('--screens') ||
    process.argv.includes('--reports') || process.argv.includes('--receipts') ||
    process.argv.includes('--prose') ||
    process.argv.includes('--alerts') ||
    process.argv.includes('--paired-limits') ||
    process.argv.includes('--sidebar') ||
    process.argv.includes('--sidebar-groups') ||
    process.argv.includes('--sidebar-keys') ||
    process.argv.includes('--appearance-product') ||
    process.argv.includes('--device-preferences') ||
    process.argv.includes('--drawer') ||
    process.argv.includes('--reading') ||
    process.argv.includes('--navigation') ||
    process.argv.includes('--account-credits') ||
    process.argv.includes('--usage') ||
    process.argv.includes('--paired') ||
    process.argv.includes('--published-pages') ||
    process.argv.includes('--artifact-revisions') ||
    process.argv.includes('--paired-content') ||
    process.argv.includes('--workflow') ||
    process.argv.includes('--workflow-dynamic') ||
    process.argv.includes('--workflow-worker')
  ) {
    await paired();
  } else if (!process.argv.includes('--start')) {
    await send('First message');
    await until(
      (s) => s.running === 0 && !s.saving && s.messages === 2 && s.outcome === 'complete',
      'Complete first turn',
    );
    await shot('answer');
    await click(603, 593);
    await type('Restored draft');
    await shutdown();
    const data = saved();
    const chat = data.chats.find((c) => c.messages.at(0)?.blocks.at(0)?.text === 'First message');
    assert(chat);
    const first = chat.messages[1];
    assert(first.blocks.some((b) => b.type === 'markdown' && b.text === 'Codex answer'));
    assert(first.blocks.some((b) => b.type === 'activity'));
    assert.equal(first.settings.connectionId, chat.settings.connectionId);
    assert.equal(chat.messages.length, 2);
    await start();
    if (!frame.state.controls['open-' + chat.id]) await press('History');
    await press('open-' + chat.id);
    await until((s) => s.messages === 2 && s.draft === 14, 'Restore draft', 5500);
    await shot('restored');
    await press('submit');
    await until(
      (s) => s.messages === 4 && !s.running && !s.saving && s.outcome === 'complete',
      'Complete turn after reopening',
      8500,
    );
    await send('[question]');
    await until((s) => s.questions === 1, 'Receive question', 7500);
    await until((s) => s.controls['answer-0'], 'Inline choices');
    await shot('inline-question');
    await press(/^answer-[a-f0-9-]{36}$/);
    await until((s) => s.panel && s.controls['submit-answers'], 'Question choices', 4500);
    await shot('question');
    await press('answer-0');
    await press('submit-answers');
    await until(
      (s) => !s.panel && !s.running && s.messages === 6 && s.outcome === 'complete' && !s.saving,
      'Return answer',
      7500,
    );
    await send('[hold]');
    await until((s) => s.running === 1 && !s.saving, 'Held run');
    await pause(650);
    await send('Queued prompt');
    await until((s) => s.queue === 1 && !s.saving, 'Queued prompt was not persisted', 7500);
    await shot('queued');
    await press('nav-add');
    await until((s) => s.messages === 0 && s.running === 1, 'New chat during concurrent run');
    await send('While waiting');
    await until(
      (s) =>
        s.chats === 2 &&
        s.messages === 2 &&
        s.outcome === 'complete' &&
        s.running === 1 &&
        !s.saving,
      'Concurrent reply',
      8500,
    );
    await press('open-' + chat.id);
    await until(
      (s) => s.queue === 1 && s.running === 1 && s.messages === 8,
      'Return to held reply',
    );
    // Revisiting a held turn gives Stop its own 500 ms double-click guard.
    // Wait for this chat's button and confirm the queue still belongs to it.
    await until((s) => s.composition.stop && !s.draft, 'Show Stop on the held turn');
    await pause(550);
    await until(
      (s) => s.composition.stop && s.queue === 1 && s.running === 1 && s.messages === 8,
      'Hold the same turn through the Stop guard',
    );
    await press('submit');
    await until(
      (s) => !s.running && s.outcome === 'cancelled' && !s.saving,
      'Cancel exact run',
      7500,
    );
    await shot('cancelled');
    await press('connections');
    await until((s) => s.page === 'Connections', 'Connections');
    await shot('connections');
    await press('exit-connections');
    await until((s) => s.page === 'Chats', 'Leave settings');
    await press('nav-add');
    await press('location-2');
    await until((s) => s.composition.agentOpen, 'Account list');
    await shot('agents');
    for (const provider of ['claude', 'gemini', 'codex']) {
      const account = data.meta.fleet.accounts.find(
        (a) => a.provider === provider && (provider !== 'codex' || a.name === 'Codex secondary'),
      );
      const connection = data.meta.fleet.connections.find((c) => c.accountId === account.id);
      if (!frame.state.composition.agentOpen) await press('location-2');
      await press('agent-' + connection.id);
      await until(
        (s) => s.provider === provider && s.models > 0 && !s.composition.agentOpen,
        'Use ' + provider,
        7500,
      );
      if (provider === 'claude') await shot('claude-welcome');
      await send('First ' + provider);
      await until(
        (s) => s.messages === 2 && s.outcome === 'complete' && !s.saving,
        'Complete ' + provider,
        10000,
      );
      await send('Continue ' + provider);
      await until(
        (s) => s.messages === 4 && s.outcome === 'complete' && !s.saving,
        'Continue ' + provider,
        10000,
      );
      await shot('continued-' + provider);
      const conversation = saved().chats.find((c) => c.settings.connectionId === connection.id);
      assert.equal(conversation.messages.length, 4);
      for (const message of conversation.messages.filter((m) => m.role === 'assistant')) {
        assert.equal(message.settings.provider, provider);
        assert.equal(message.settings.connectionId, connection.id);
        assert.equal(message.status, 'complete');
      }
      await press('nav-add');
      await until((s) => s.messages === 0, 'Return to a fresh chat');
    }
    await send('[hold]');
    await until((s) => s.running === 1 && !s.saving, 'Held turn for steering');
    await pause(550);
    await click(603, 593);
    await type('Go on');
    await press('steer');
    await until(
      (s) => !s.running && !s.draft && s.outcome === 'complete' && !s.saving,
      'Steer the held reply',
      8000,
    );
    await shot('steered');
    assert(saved().chats.find((c) => c.messages.at(-1)?.steering?.length > 0));
    await send('[failure]');
    await until((s) => !s.running && s.outcome === 'error' && !s.saving, 'Preserve failure', 8000);
    await send('Try again');
    await until(
      (s) => !s.running && s.outcome === 'complete' && !s.saving,
      'Recover from failed reply',
      8000,
    );
    await shot('recovered');
  }
  await shutdown();
  if (storage) storage.verifyClosed();
  if (
    !storage && !balance && !replyJourney && !repositoryCase && !checkCapacity && !revision && !viewerRevisions && !process.argv.some((arg) =>
      [
        '--start',
        '--first-send',
        '--folders',
        '--composition',
        '--contexts',
        '--titles',
        '--accounts',
        '--fleet',
        '--terminal-login',
        '--context-links',
        '--inventory',
        '--cli-updates',
        '--about',
        '--app-updates',
        '--recovery',
        '--large-diff',
        '--history',
        '--instructions',
        '--compaction',
        '--idle-compact',
        '--queue',
        '--takeover',
        '--persistent',
        '--unclaimed',
        '--interruptions',
        '--administration',
        '--sync-recovery',
        '--relay-lifecycle',
        '--remote-controls',
        '--relay-jobs',
        '--relay-versions',
        '--viewer-handoff',
        '--legacy-images',
        '--chat-collisions',
        '--viewer-drafts',
        '--portability',
        '--screens',
        '--reports',
        '--receipts',
        '--prose',
        '--alerts',
        '--paired-limits',
        '--sidebar',
        '--sidebar-groups',
        '--sidebar-keys',
        '--appearance-product',
        '--device-preferences',
        '--drawer',
        '--reading',
        '--navigation',
        '--account-credits',
        '--usage',
        '--paired',
        '--images',
        '--accessibility',
        '--window',
        '--forms',
        '--limits',
        '--limit-switch',
        '--plans',
        '--content',
        '--published-pages',
        '--artifact-revisions',
        '--paired-content',
        '--workflow',
        '--workflow-chat',
        '--workflow-worker',
        '--workflow-dynamic',
      ].includes(arg),
    )
  ) {
    const original = saved().chats.find((c) => c.messages.length === 8);
    assert.equal(original.messages[2].blocks[0].text, 'Restored draft');
    assert.equal(original.messages[5].questions[0].status, 'answered');
    assert.equal(original.messages[7].status, 'cancelled');
    console.log('GPUI process journey passed');
  }
} catch (error) {
  if (handle) await shot('failure').catch(() => {});
  throw error;
} finally {
  writeFileSync(
    join(out, 'frames.json'),
    JSON.stringify(
      frames.map((s) => JSON.parse(s)),
      null,
      2,
    ),
  );
  if (pid && handle && !(await closed())) await shutdown().catch(() => {});
  desktop.close();
  guard.close();
  const cleanupBy = Date.now() + 5000;
  while (true) {
    try {
      unlinkSync(exe);
      break;
    } catch (error) {
      if (!['EPERM', 'EBUSY'].includes(error.code)) throw error;
      if (Date.now() >= cleanupBy) {
        console.warn('Fixture executable still in use in', out);
        break;
      }
      await pause(100);
    }
  }
}
