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

const [provider, consent, option] = process.argv.slice(2);
const haiku = provider === 'claude' && option === '--haiku';
if (
  process.platform !== 'win32' ||
  !['codex', 'claude', 'gemini'].includes(provider) ||
  consent !== '--use-installed-login' ||
  (option && !haiku)
)
  throw Error(
    'Specify a provider and --use-installed-login only with authorization to use its quota.',
  );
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
const temp = join(output, 'temp');
mkdirSync(temp);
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
    'PATH',
    'USERPROFILE',
  ].flatMap((k) => (process.env[k] ? [[k, process.env[k]]] : [])),
);
assert(env.USERPROFILE && env.PATH);
const test = {
  ...env,
  HOME: join(output, 'home'),
  TMP: temp,
  TEMP: temp,
  LOCALAPPDATA: join(output, 'local'),
  APPDATA: join(output, 'roaming'),
  PSModuleAnalysisCachePath: join(temp, 'ModuleAnalysisCache'),
  STUDIO_GPUI_PROFILE: profile,
  STUDIO_GPUI_VERIFY_INSTALLED: provider,
  STUDIO_GPUI_PROBE: '1',
};
for (const key of ['HOME', 'LOCALAPPDATA', 'APPDATA']) mkdirSync(test[key]);
process.chdir(output);
const desktop = hiddenDesktop(test);
const geometry = join(profile, 'tmp', 'geometry.json');
const report = { provider, auth: 'pending', models: 0, replies: [], closed: false };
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
    while (alive()) await pause(120);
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
const nonce = 'WILLOW' + randomBytes(5).toString('hex').toUpperCase();
// Only compare identities in our own profile. Never emit the session or transcript.
let session;
async function send(number, prompt) {
  const [, y] = state.controls.submit;
  await click(548, y - 42);
  assert(await desktop.type(handle, prompt, 9));
  await until('draft', (s) => s.draft === prompt.length);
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
    matched: answer === nonce,
    usage: Boolean(message.usage),
    category,
  };
  if (message.status === 'complete') {
    assert(/^[a-f\d-]{36}$/i.test(chat.id));
    const path = realpathSync(join(profile, 'native-sessions', chat.id + '.json'));
    assert.equal(dirname(path), join(profile, 'native-sessions'));
    const { id } = JSON.parse(readFileSync(path, 'utf8'));
    assert(typeof id === 'string' && id.length > 0, 'Missing session identity');
    result.sameSession = !session || id === session;
    session ??= id;
  }
  report.replies.push(result);
  console.log(provider, 'turn', number, JSON.stringify(result));
  if (message.status !== 'complete' || !result.matched) throw Error('Test reply did not match.');
}
try {
  await start();
  if (haiku) {
    await press('model');
    await until(
      'provider models',
      (s) => s.panel && Object.keys(s.controls).some((k) => /^model-.+/.test(k)),
    );
    const choice = Object.keys(state.controls).find((k) => /^model-.*haiku/i.test(k));
    if (!choice) throw Error('Haiku unavailable in the catalog.');
    await press(choice);
    await until('select model', (s) => !s.panel && !s.saving);
  }
  await send(
    1,
    'Reply with exactly this case-sensitive test word, without punctuation or formatting. Do not use any tools. ' +
      nonce,
  );
  const chat = saved().id;
  await send(2, 'Repeat only the test word from my first message. Do not use tools.');
  await close();
  report.closed = false;
  await start();
  if (!state.messages) {
    if (!state.controls['open-' + chat]) await press('History');
    await press('open-' + chat);
  }
  await until('restore', (s) => s.messages === 4 && !s.saving);
  await send(
    3,
    'Return the case-sensitive word I asked you to repeat earlier. Only the word, without tools or formatting.',
  );
  assert.equal(saved().id, chat);
  assert(report.replies.every((reply) => reply.sameSession), 'The CLI changed sessions.');
  console.log(provider, 'continued with the same native session after restart');
} finally {
  // Never kill a provider or modify a CLI profile to finish this check.
  try {
    if (handle && alive()) await close();
  } finally {
    writeFileSync(join(output, 'result.json'), JSON.stringify(report, null, 2));
    desktop.close();
  }
}
