// Windows UI Automation and WM_NCHITTEST against one synthetic GPUI
// window. No browser DOM, desktop-wide lookup, key values or cursor APIs.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { delimiter, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as pause } from 'node:timers/promises';

const labels = [
  'Agent Studio',
  'New conversation',
  'Search conversations',
  'Search screens',
  'Search workflows',
  'Clear search',
  'Active',
  'History',
  'Active conversations',
  'Conversation history',
  'No active conversations',
  'No conversations in History',
  'Screens',
  'Settings',
  'Connections',
  'Minimize window',
  'Maximize window',
  'Close window',
  'Send message',
  'Save template',
  'Reply time, usage and cost',
  'Time report',
  'Files edited 0',
  'Fork from here',
  'Appearance',
  'Dark',
  'Light',
  'Graphite',
  'Black',
  'Solarized Dark',
  'Close',
  'Cancel',
  'Choose a folder',
  'Filter folders',
  'Use this folder',
  'Quick access',
  'Folder',
  'Standalone',
  'Choose project',
  'Agent',
  'Workflow',
  'Open conversations',
  'Due two',
  'Due two, snoozed',
  'Keys one',
  'Keys two',
  'Keys three',
  'Move Keys one to history',
  'Move Keys two to history',
  'Move Keys three to history',
  'Open',
  'Snooze again',
];

export function client({ env, profile, out, pid, handle }) {
  const sys = join(env.SystemRoot, 'System32');
  const home = join(profile, 'home');
  return (action = 'read', target = '', points = []) => {
    const script = fileURLToPath(new URL('native-access.ps1', import.meta.url));
    const response = execFileSync(
      join(sys, 'WindowsPowerShell/v1.0/powershell.exe'),
      [
        '-NoProfile',
        '-NonInteractive',
        '-File',
        script,
        '-Parent',
        String(process.pid),
        '-Application',
        String(pid),
        '-Window',
        String(handle),
      ],
      {
        input: JSON.stringify({ labels: action === 'hit' ? [] : labels, action, target, points }),
        env: {
          ...env,
          PATH: [sys, env.SystemRoot, join(sys, 'WindowsPowerShell/v1.0')].join(delimiter),
          PSModuleAnalysisCachePath: join(out, 'AutomationModuleAnalysisCache'),
          HOME: home,
          USERPROFILE: home,
          TEMP: join(profile, 'tmp'),
          TMP: join(profile, 'tmp'),
          LOCALAPPDATA: join(profile, 'local'),
          APPDATA: join(profile, 'roaming'),
        },
        cwd: out,
        windowsHide: true,
        encoding: 'utf8',
        stdio: ['pipe', 'pipe', 'inherit'],
      },
    );
    return JSON.parse(response);
  };
}

function hitMap(s, run) {
  const scale = s.scale;
  const checks = [];
  const at = (x, y, value, region) => checks.push({ x, y, value, region });
  const center = (key, value) => {
    const [x, y, w, h] = s.controls[key];
    at(Math.round((x + w / 2) * scale), Math.round((y + h / 2) * scale), value, key);
  };
  const stripe = (key, x, y, width, height, step) => {
    const start = Math.ceil(x * scale),
      end = Math.floor((x + width) * scale);
    assert(end > start, 'Positive ' + key + ' width');
    for (const offset of [-7, 0, 7]) {
      const yy = Math.round((y + height / 2 + offset) * scale);
      for (let xx = start; xx < end; xx += step) at(xx, yy, 2, key);
      at(end - 1, yy, 2, key);
    }
  };
  // Each physical column through the logo (including the dot), text,
  // intervening spaces and the otherwise empty portion of the home row.
  stripe('wordmark', ...s.controls.home, 1);
  const [right, top, , height] = s.controls.Minimize;
  const left = s.sidebarWidth + 20;
  stripe('title', left, top, right - left - 5, height, Math.max(1, Math.round(6 * scale)));
  for (const key of [
    'nav-add',
    'Active',
    'nav-search',
    'settings',
    'connections',
    'composer-text',
  ]) {
    center(key, 1); // HTCLIENT
  }
  center('Minimize', 8);
  center('Maximize', 9);
  center('Close', 20);
  const { hits } = run(
    'hit',
    '',
    checks.flatMap(({ x, y }) => [x, y]),
  );
  assert.equal(hits.length, checks.length);
  const wrong = checks.flatMap((p, i) => (hits[i] === p.value ? [] : [{ ...p, actual: hits[i] }]));
  if (wrong.length)
    console.log(
      'First unexpected hit in each region',
      Object.fromEntries(
        [...new Set(wrong.map((p) => p.region))].map((key) => [
          key,
          wrong.find((p) => p.region === key),
        ]),
      ),
    );
  assert.equal(wrong.length, 0, 'Caption, client and system hit zones');
  console.log('WM_NCHITTEST', checks.length, 'client-coordinate samples at scale', scale);
}

function named(report, name, role = 'Button') {
  const matches = report.controls.filter(
    (r) => r.name === name && r.role === 'ControlType.' + role,
  );
  assert.equal(matches.length, 1, 'Unique ' + name + ' ' + role);
  const value = matches[0];
  assert(
    value.visible && value.width > 0 && value.height > 0,
    name + ' has an accessible rectangle',
  );
  return value;
}

export async function nativeAccess(driver) {
  const { until, state, input, shot, press } = driver;
  const run = client(driver);
  const observe = async (label) => {
    const tree = run();
    console.log(
      label,
      tree.count,
      'nodes, fixture labels',
      tree.controls
        .map((c) => [
          c.name,
          c.role.slice(12),
          c.focused ? 'focused' : c.enabled ? 'enabled' : 'disabled',
        ])
        .join(' | '),
    );
    assert(tree.count > 0, 'The Accessibility provider returned a semantic tree');
    return tree;
  };
  await until(
    (s) =>
      s.ready &&
      s.page === 'Chats' &&
      s.controls.home &&
      s.controls.Minimize &&
      s.controls.settings,
    'Window chrome',
  );
  hitMap(state(), run);
  assert(await driver.focused(), 'Hidden desktop owns its input focus');
  run('activate');
  const ready = await observe('Welcome');
  const settings = named(ready, 'Settings');
  assert(settings.focusable && settings.invoke);
  assert(named(ready, 'Connections').invoke);
  assert(named(ready, 'New conversation').invoke);
  assert(named(ready, 'Agent Studio').invoke);
  assert(named(ready, 'Search conversations', 'Edit').focusable);
  assert.equal(named(ready, 'Send message').enabled, false, 'Empty composer');
  for (const key of ['Minimize window', 'Maximize window', 'Close window'])
    assert(named(ready, key).invoke);
  await shot('accessible-home');
  assert(named(ready, 'Active', 'TabItem').focusable);
  assert(named(ready, 'Active conversations', 'Pane').focusable);
  assert(named(ready, 'No active conversations', 'StatusBar').visible);
  run('focus', 'Active');
  input('right');
  await until((s) => s.navigation.history && s.controls['nav-empty'], 'Arrow to empty History');
  const history = await observe('Empty History');
  assert(named(history, 'History', 'TabItem').focused);
  assert(named(history, 'No conversations in History', 'StatusBar').visible);
  input('down');
  await until((s) => s.navigation.focused, 'Arrow down to empty panel');
  assert(named(await observe('History panel'), 'Conversation history', 'Pane').focused);
  input('backtab');
  await until((s) => !s.navigation.focused, 'Shift+Tab returns to History');
  assert(named(await observe('History tab'), 'History', 'TabItem').focused);
  input('home');
  await until((s) => !s.navigation.history && s.controls['nav-empty'], 'Home selects Active');
  input('tab');
  await until((s) => s.navigation.focused, 'Tab reaches empty Active panel');
  assert(named(await observe('Active panel'), 'Active conversations', 'Pane').focused);
  run('invoke', 'Settings');
  await until((s) => s.page === 'Settings', 'Use Windows InvokePattern');
  await shot('accessible-settings');
  input('escape');
  await until((s) => s.page === 'Chats' && !s.panel, 'Leave Settings');
  run('focus', 'Connections');
  await pause(100);
  assert(named(await observe('Focus'), 'Connections').focused, 'UIA moved keyboard focus');
  input('enter');
  await until((s) => s.page === 'Connections', 'Keyboard activates UIA focus');
  input('escape');
  await until(
    (s) => s.page === 'Chats' && !s.panel && s.controls['location-1'],
    'Leave Connections',
  );
  // UI Automation sends Expand/Collapse for a stateful disclosure.
  // It never requests Invoke for this control.
  const closed = named(run('expand', 'Folder'), 'Folder', 'ComboBox');
  assert(closed.expandable && !closed.expanded && !closed.invoke);
  await until((s) => s.controls['project-browse'], 'UIA Expand opens the folder picker', 5500);
  const open = named(run('collapse', 'Folder'), 'Folder', 'ComboBox');
  assert(open.expandable && open.expanded && !open.invoke);
  await until((s) => !s.controls['project-browse'], 'UIA Collapse closes the folder picker', 5500);
  assert(!named(run(), 'Folder', 'ComboBox').expanded);
  await press('location-1');
  await until((s) => s.controls['project-browse'], 'Folder list opens');
  const menu = await observe('Folder popover');
  assert(named(menu, 'Folder', 'List').visible);
  assert(named(menu, 'Folder', 'ComboBox').focusable);
  assert(named(menu, 'Settings').invoke, 'Non-modal popover keeps surrounding controls');
  await press('project-browse');
  await until(
    (s) => s.panel && s.controls['folder-filter'] && s.controls['cancel-folder'],
    'Open folder dialog',
  );
  await shot('accessible-folder');
  const dialog = await observe('Choose a folder');
  assert(
    dialog.controls.some((c) => c.name === 'Choose a folder' && c.visible),
    'Named dialog',
  );
  const filter = named(dialog, 'Filter folders', 'Edit');
  assert(filter.focusable && filter.focused, 'Dialog focus belongs to the filter');
  assert(named(dialog, 'Cancel').invoke && named(dialog, 'Close').invoke);
  assert(
    !dialog.controls.some((c) => ['Settings', 'Connections', 'Send message'].includes(c.name)),
    'The active dialog hides unrelated controls from the accessibility tree',
  );
  input('escape');
  await until(
    (s) => !s.panel && !s.controls['folder-filter'] && s.controls.settings,
    'Dismiss folder dialog',
  );
  const restored = await observe('Dismissed');
  assert(named(restored, 'Settings').invoke);
  assert(
    named(restored, 'Folder', 'ComboBox').focused,
    'Escape returns focus to the folder picker',
  );
  // An unclosed placeholder invalidates the template even though the
  // editor is still editable. The same button must recover on correction.
  await press('templates');
  await press('template-new');
  await press('template-name');
  assert(await driver.raw('Keyboard fixture'));
  await press('template-body');
  assert(await driver.raw('Plan {{topic'));
  const incomplete = named(await observe('Unclosed field'), 'Save template');
  assert.equal(incomplete.enabled, false, 'Unavailable template reports disabled through UIA');
  assert(await driver.raw('}}'));
  const complete = named(await observe('Closed field'), 'Save template');
  assert(complete.enabled && complete.invoke, 'Correcting the template restores UIA activation');
  await press('template-cancel');
  await press('template-close');
  await until((s) => !s.panel && s.controls.templates, 'Close template editor without saving');
  console.log(
    'Native AccessKit labels, InvokePattern, focus, modal isolation, Escape and caption map passed',
  );
}
