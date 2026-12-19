// Explicit paid test only. The normal verify pipeline never calls this file.
// Each provider gets its own new workspace and Standalone chat. Pass no keys,
// API tokens, CLI session identifiers, workspace directory or project path.
import { hiddenDesktop } from '../../scripts/hidden-desktop.mjs';
import {
  mkdirSync,
  mkdtempSync,
  existsSync,
  readFileSync,
  writeFileSync,
  realpathSync,
  copyFileSync,
} from 'node:fs';
import { join, resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as pause } from 'node:timers/promises';
import { execFileSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import assert from 'node:assert/strict';

import { installedEnvironment } from './installed-environment.mjs';
import { preferences } from './preferences.mjs';
import { checkCut, checkProposal, nativeSelection } from './installed-approval.mjs';

const { provider, haiku, structured, compact, plan, rewind } = nativeSelection(process.argv.slice(2));
if (process.platform !== 'win32') throw Error('Requires Windows.');
const cwd = fileURLToPath(new URL('..', import.meta.url));
const base = resolve(cwd, '../artifacts/gpui');
mkdirSync(base, { recursive: true });
const output = realpathSync(mkdtempSync(join(base, 'installed-' + provider + '-')));
const profile = join(output, 'profile');
console.log(output);
mkdirSync(profile);
const target = JSON.parse(
  execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'], { cwd }),
).target_directory;
const exe = join(output, 'studio-gpui.exe');
copyFileSync(join(target, 'release', 'studio-gpui.exe'), exe);
const test = {
  ...installedEnvironment(output),
  STUDIO_GPUI_PROFILE: profile,
  STUDIO_GPUI_VERIFY_INSTALLED: provider,
  STUDIO_GPUI_PROBE: '1',
};
process.chdir(output);
const desktop = hiddenDesktop(test);
const geometry = join(profile, 'tmp', 'geometry.json');
const report = { provider, structured, compact, plan, rewind, auth: 'pending', models: 0, replies: [], closed: false };
let pid, handle, state, window;
const alive = () => {
  if (!pid) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};
async function until(what, predicate, timeout = 30000) {
  const started = Date.now();
  let noted = started;
  for (;;) {
    if (!alive()) throw Error('Window exited during ' + what);
    const windows = await desktop.windows(pid);
    window = windows.find((w) => w.visible && w.title.startsWith('[GPUI workspace]'));
    if (window && existsSync(geometry)) {
      handle = window.window;
      const next = JSON.parse(readFileSync(geometry, 'utf8'));
      if (next.pid === pid) {
        state = next;
        if (state.error || state.failedSave)
          throw Error('Isolated workspace failed during ' + what);
        if (predicate(state)) return state;
      }
    }
    if (Date.now() - noted > 30000) {
      console.log(provider, what, 'waiting');
      noted = Date.now();
    }
    if (Date.now() - started > timeout && !state?.running)
      throw Error('No response during ' + what);
    await pause(85);
  }
}
async function click(x, y) {
  const px = Math.round(
    window.x + (window.width - state.width * state.scale) / 2 + x * state.scale,
  );
  const py = Math.round(window.y + y * state.scale);
  const [hit] = await desktop.hit(px, py);
  if (hit?.window !== handle) throw Error('Another window obscures this test.');
  if ((await desktop.click(px, py)).window !== handle) throw Error('Lost test window.');
}
async function press(key) {
  const frame = await until('find control', (s) => s.controls[key]);
  const [x, y, width, height] = frame.controls[key];
  await click(x + width / 2, y + height / 2);
}
async function start() {
  pid = await desktop.start(exe, output);
  await until(
    'startup',
    (s) =>
      s.ready &&
      s.provider === provider &&
      (s.auth === 'login' ||
        s.auth === 'unverified' ||
        (s.available === 1 && (s.models || s.warning))),
    60000,
  );
  assert(
    existsSync(join(profile, '.studio-installed-clis')) &&
      !existsSync(join(profile, '.studio-native')) &&
      !existsSync(join(profile, '.studio-qa')),
  );
  // Verification never starts a relay bridge or a connection loop.
  assert.equal(state.relay, null);
  report.auth = state.auth || (state.available === 1 ? 'ready' : 'unverified');
  // Startup warnings can precede discovery. Require the authenticated
  // provider's real catalog before counting models or sending a paid prompt.
  if (report.auth === 'ready')
    await until('provider catalog', (s) => s.provider === provider && s.models > 0, 60000);
  report.models = state.models;
  console.log(provider, 'CLI readiness', report.auth, 'catalog size', state.models);
  if (report.auth !== 'ready') throw Error('CLI login is not available.');
  await desktop.activate(handle);
  const { width, height, scale } = state;
  await desktop.place(
    handle,
    0,
    0,
    Math.round(window.width + (1200 - width) * scale),
    Math.round(window.height + (760 - height) * scale),
  );
  await until(
    'window geometry',
    (s) => Math.abs(s.width - 1200) < 1 && Math.abs(s.height - 760) < 1,
  );
}
async function close() {
  if (!pid) return;
  if (handle && state && alive()) {
    const [x, y, width, height] = state.controls.Close;
    await click(x + width / 2, y + height / 2);
    const at = Date.now();
    let requested = false;
    while (alive()) {
      await pause(120);
      if (requested || Date.now() - at < 3000 || !alive()) continue;
      const next = JSON.parse(readFileSync(geometry, 'utf8'));
      // A modal can consume the first click without closing the window.
      // Only request a normal OS close on this test's idle, saved window.
      if (next.pid === pid && !next.running && !next.saving) {
        requested = true;
        windowInput('close');
      }
    }
  }
  pid = handle = undefined;
  report.closed = true;
}
function saved() {
  const index = JSON.parse(readFileSync(join(profile, 'workspace.json'), 'utf8'));
  assert.equal(index.version, 4);
  assert.equal(index.chats.length, 1);
  const item = index.chats[0];
  const file = realpathSync(join(profile, 'chats', item.file));
  assert.equal(dirname(file), join(profile, 'chats'));
  return JSON.parse(readFileSync(file, 'utf8'));
}
const schema = JSON.stringify({
  type: 'object',
  properties: { word: { type: 'string' }, count: { type: 'integer' } },
  required: ['word', 'count'],
  additionalProperties: false,
});
function windowInput(action, px = 0, py = 0, dy = 0) {
  execFileSync(
    join(test.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
    [
      '-NoProfile',
      '-NonInteractive',
      '-File',
      join(cwd, 'qa/window-input.ps1'),
      '-Parent',
      String(process.pid),
      '-Application',
      String(pid),
      '-Window',
      String(handle),
      '-Action',
      action,
      '-X',
      String(px),
      '-Y',
      String(py),
      '-Delta',
      String(dy),
    ],
    { windowsHide: true, stdio: ['ignore', 'pipe', 'inherit'] },
  );
}
function controls() {
  return preferences({
    press,
    until: (test, title) => until(title, test),
    input: (action, x, y, dy) => {
      assert.equal(action, 'wheel');
      const px = Math.round(
        window.x + (window.width - state.width * state.scale) / 2 + x * state.scale,
      );
      const py = Math.round(window.y + y * state.scale);
      windowInput(action, px, py, dy);
    },
  });
}

async function configureOutput() {
  const { tap } = controls();
  await press('chat-settings');
  await until('output editor', (s) => s.panel && s.instructions.dialog?.provider === provider);
  await tap('output-schema', true);
  assert(await desktop.type(handle, schema, 9));
  await until(
    'output schema',
    (s) => s.instructions.dialog?.valid && !s.instructions.dialog.errors[0],
  );
  await tap('save-panel', true);
  await until('save schema', (s) => !s.panel && !s.saving && !s.instructions.dialog);
}

function expectedOutput(text, expected) {
  if (!structured) return text === expected;
  try {
    const value = JSON.parse(text);
    return value?.word === nonce && value.count === 3 && Object.keys(value).length === 2;
  } catch {
    return false;
  }
}

const nonce = 'WILLOW' + randomBytes(5).toString('hex').toUpperCase();
// Only compare identities in our own profile. Never emit the session or transcript.
let session;
function sessionRecord(chat) {
  assert(/^[a-f\d-]{36}$/i.test(chat.id));
  const path = realpathSync(join(profile, 'native-sessions', chat.id + '.json'));
  assert.equal(dirname(path), join(profile, 'native-sessions'));
  const record = JSON.parse(readFileSync(path, 'utf8'));
  assert(typeof record.id === 'string' && record.id.length > 0, 'Missing session identity');
  return record;
}
function binding(chat) {
  return sessionRecord(chat).id;
}
async function compactChat() {
  await press('usage-strip');
  await until(
    'manual compaction',
    (s) => s.panel && s.compaction.manual && s.controls['compact-now'],
  );
  // The usage rows can finish loading after the dialog is mounted.
  // Click once after the visible control stops moving.
  const picker = controls();
  let previous;
  await until('stable compaction action', (s) => {
    const current = s.controls['compact-now'];
    if (!s.panel || !current || !s.compaction.manual) return false;
    const sample = JSON.stringify([current, s.controls['panel-scroll']]);
    if (!previous || sample !== previous.sample) {
      previous = { sample, at: Date.now() };
      return false;
    }
    return Date.now() - previous.at > 400;
  });
  await picker.show('compact-now', true);
  const visible = await until('visible compaction action', (s) => {
    const rect = s.controls['compact-now'];
    const clip = s.controls['panel-scroll'];
    if (!rect || !clip || !s.compaction.manual) return false;
    const [, y, , h] = rect;
    return y + h / 2 > clip[1] && y + h / 2 < clip[1] + clip[3];
  });
  const [x, y, width, height] = visible.controls['compact-now'];
  console.log(provider, 'compact control', x, y, width, height, visible.controls['panel-scroll']);
  await click(x + width / 2, y + height / 2);
  await until(
    'compact',
    (s) => s.messages === 6 && !s.panel && !s.running && !s.saving && s.outcome !== 'running',
  );
  const chat = saved();
  assert(chat.messages.length === 6 && chat.messages[4].blocks[0].text === '/compact');
  const message = chat.messages[5];
  assert(message.role === 'assistant' && message.settings.provider === provider);
  if (haiku) assert(/haiku/i.test(message.settings.model));
  const result = {
    status: message.status,
    manual: message.compact === true && !chat.messages[4].idleCompact,
    events: message.compactions?.length ?? 0,
    sameSession: binding(chat) === session,
    limit: Boolean(message.usageLimit),
  };
  report.compaction = result;
  console.log(provider, 'compaction', JSON.stringify(result));
  assert(result.status === 'complete' && result.manual && result.events > 0 && result.sameSession);
}
async function typeDraft(prompt) {
  const [, y] = state.controls.submit;
  await click(548, y - 42);
  assert(await desktop.type(handle, prompt, 9));
  await until('draft', (s) => s.draft === prompt.length);
}

// The test provider can only be asked to repeat a disposable random word.
// A different generated proposal must stop before the Implement button.
async function proposedPlan() {
  if (!state.plan) {
    await press('plan-mode');
    await press('mode-plan');
  }
  await until('Plan mode', (s) => s.plan && !s.saving);
  const step = 'Reply with exactly ' + nonce + ' and no other text.';
  const request =
    'This is a text-only test. Do not use tools, inspect files or change anything. ' +
    'Use Plan mode to propose this one-step plan. The body inside the proposed_plan ' +
    'tags must be this exact sentence with no other content, heading or formatting. ' +
    step;
  await typeDraft(request);
  await press('submit');
  await until('submitted proposal request', (s) => s.messages === 2 && !s.draft);
  await until('plan delivery', (s) => !s.running && !s.saving && s.outcome !== 'running');
  const first = saved();
  const proposal = first.messages[1];
  assert(first.messages.length === 2 && first.messages[0].blocks[0].text === request);
  const verified = checkProposal(proposal, step);
  console.log(provider, 'proposal', JSON.stringify(verified));
  report.proposal = verified;
  assert(Object.values(verified).every(Boolean), 'Expected the exact text-only plan');
  const session = binding(first);
  await until('Implement control', (s) => s.plan && s.controls['implement-plan']);
  const draft = 'Preserve this separate draft';
  await typeDraft(draft);
  await press('implement-plan');
  await until(
    'implement in Build mode',
    (s) => s.messages === 4 && !s.plan && !s.running && !s.saving && s.outcome !== 'running',
  );
  const final = saved();
  const [,, implementation, reply] = final.messages;
  const response = reply.blocks.filter((b) => b.type === 'markdown').map((b) => b.text).join('\n').trim();
  const result = {
    complete: reply.status === 'complete',
    matched: response === nonce,
    build: !reply.settings.planMode && !final.settings.planMode,
    retained: final.messages[1].proposedPlans?.[0]?.text?.trim() === step,
    triggered: implementation.role === 'user' && implementation.blocks[0].text === 'Please implement the plan.',
    single: final.messages.length === 4 && !state.controls['implement-plan'],
    sameSession: final.id === first.id && binding(final) === session,
    draft: state.draft === draft.length,
    usage: !!reply.usage,
  };
  report.implementation = result;
  console.log(provider, 'implementation', JSON.stringify(result));
  assert(Object.values(result).every(Boolean), 'Expected completed implementation with preserved draft');
}

async function exerciseCut() {
  const discarded = 'MAPLE' + randomBytes(5).toString('hex').toUpperCase();
  const echo = (word) =>
    'Repeat only this exact word. No tools, punctuation, formatting or other text. ' + word;
  await send(1, echo(nonce));
  await send(2, echo(discarded), discarded);
  const original = saved();
  const before = sessionRecord(original);
  assert(report.replies.every((r) => r.sameSession && r.usage));
  const action = 'rewind-' + original.messages[2].id;
  async function cut() {
    await press(action);
    await until('rewound composer', (s) => !s.saving && !s.busyHistory &&
      s.messages === 2 && s.draft === echo(discarded).length && s.rewound);
    const snapshot = saved();
    assert(snapshot.rewind.removed.length === 2 &&
      snapshot.rewind.removed[0].id === original.messages[2].id);
  }
  await cut();
  await press('undo-rewind');
  await until('restore the original history', (s) => !s.saving && !s.busyHistory &&
    s.messages === 4 && !s.draft && !s.rewound && s.controls[action]);
  const restored = saved();
  assert(restored.messages.every((m, i) => m.id === original.messages[i].id) &&
    binding(restored) === before.id);
  await cut();
  await press('composer-text');
  windowInput('selectall');
  windowInput('backspace');
  await until('replace the removed prompt', (s) => !s.draft);
  const replacement = 'Return just the most recent test word I supplied for you to repeat. ' +
    'Do not use tools. Reply with the word only.';
  await send(2, replacement);
  const revised = saved();
  const after = sessionRecord(revised);
  const result = {
    ...checkCut(original, before, revised, after),
    request: revised.messages[2].blocks[0].text === replacement,
    counted: report.replies[2].usage,
  };
  report.cut = result;
  console.log(provider, 'rewind and replace', JSON.stringify(result));
  assert(Object.values(result).every(Boolean), 'Expected a native cut with the kept turn');
  session = after.id;
  await close();
  report.closed = false;
  await start();
  if (!state.messages) {
    if (!state.controls['open-' + original.id]) await press('History');
    await press('open-' + original.id);
  }
  await until('restore branch', (s) => s.messages === 4 && !s.saving && !s.rewound);
  await send(3, 'Repeat the previous word once more, without formatting or tools.');
  assert(report.replies[3].sameSession && report.replies[3].usage && saved().id === original.id);
  report.branchRestored = true;
}

async function send(number, prompt, expected = nonce) {
  await typeDraft(prompt);
  await press('submit');
  await until('submit', (s) => s.messages === number * 2 && !s.draft);
  await until(
    'reply',
    (s) => s.messages === number * 2 && !s.running && !s.saving && s.outcome !== 'running',
  );
  const chat = saved();
  const message = chat.messages.at(-1);
  assert(chat.messages.length === number * 2);
  assert(message.role === 'assistant' && message.settings.provider === provider);
  if (haiku) assert(/haiku/i.test(message.settings.model));
  const answer = message.blocks
    .filter((b) => b.type === 'markdown')
    .map((b) => b.text)
    .join('\n')
    .trim();
  const errors = [message.error, message.usageLimit?.text, answer].filter(Boolean).join(' ');
  const category =
    message.status === 'complete'
      ? null
      : /limit|quota|credit/i.test(errors)
        ? 'quota'
        : /log.?in|sign.?in|unauth|authenti/i.test(errors)
          ? 'login'
          : /unavailable|connect|network|timeout/i.test(errors)
            ? 'connectivity'
            : /unknown option|argument|unrecognized|invalid option/i.test(errors)
              ? 'arguments'
              : /profile|Standalone/i.test(errors)
                ? 'profile'
                : 'provider';
  const result = {
    status: message.status,
    matched: expectedOutput(answer, expected),
    usage: Boolean(message.usage),
    category,
  };
  if (message.status === 'complete') {
    if (structured) {
      assert(message.settings.outputSchema === schema && chat.settings.outputSchema === schema);
      const frame = await until(
        'structured reply',
        (s) => s.controls['structured-output'] && s.controls['copy-code'],
      );
      assert(!frame.controls['run-code'] && !frame.viewer.visible);
    }
    const id = binding(chat);
    result.sameSession = !session || id === session;
    session ??= id;
  }
  report.replies.push(result);
  console.log(provider, 'turn', number, JSON.stringify(result));
  if (message.status !== 'complete' || !result.matched) throw Error('Test reply did not match.');
}
async function chooseHaiku() {
  // Model probes expose position only. Verify the saved selection in our
  // disposable workspace, without logging the catalog or sending a prompt
  // to an unrequested model.
  const selected = () => {
    const { rest } = JSON.parse(readFileSync(join(profile, 'workspace.json'), 'utf8'));
    return /haiku/i.test(rest.preferences.modelByProvider.claude || '');
  };
  const count = state.models;
  for (let i = 0; i < count; i++) {
    if (state.composition.modelIndex !== i) {
      await press('model');
      const item = 'model-item-' + i;
      await until('provider models', (s) => s.controls[item]);
      await press(item);
      await until(
        'select model',
        (s) => s.composition.modelIndex === i && !s.controls[item] && !s.saving,
      );
    }
    if (selected()) return;
  }
  throw Error('Haiku unavailable in the catalog.');
}

try {
  await start();
  if (haiku) await chooseHaiku();
  if (rewind) {
    await exerciseCut();
  } else if (plan) {
    await proposedPlan();
  } else if (structured) {
    await configureOutput();
    await send(
      1,
      'Return the object specified by the output schema. Set count to 3 and word to ' +
        nonce +
        '. Return only the structured answer. Do not run commands, browse or access files.',
    );
    assert(report.replies[0].usage);
    console.log(provider, 'validated schema, JSON, usage and literal output controls');
  } else {
    await send(
      1,
      'Reply with exactly this case-sensitive test word, without punctuation or formatting. Do not use any tools. ' +
        nonce,
    );
    const chat = saved().id;
    await send(2, 'Repeat only the test word from my first message. Do not use tools.');
    if (compact) await compactChat();
    await close();
    report.closed = false;
    await start();
    if (!state.messages) {
      if (!state.controls['open-' + chat]) await press('History');
      await press('open-' + chat);
    }
    await until('restore', (s) => s.messages === (compact ? 6 : 4) && !s.saving);
    if (compact) assert(saved().messages[5].compactions?.length === report.compaction.events);
    await send(
      compact ? 4 : 3,
      'Return the case-sensitive word I asked you to repeat earlier. Only the word, without tools or formatting.',
    );
    assert.equal(saved().id, chat);
    assert(report.replies.every((reply) => reply.sameSession), 'The CLI changed sessions.');
    console.log(provider, 'continued with the same native session after restart');
  }
} finally {
  // Never kill a provider or modify a CLI profile to finish this check.
  try {
    if (handle && alive()) await close();
  } finally {
    writeFileSync(join(output, 'result.json'), JSON.stringify(report, null, 2));
    desktop.close();
  }
}
