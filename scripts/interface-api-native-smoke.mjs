// Opt-in check, in a real window, that the page reaches the app only through its one interface API
// (docs/RUST-MIGRATION.md, ticket 11; src-tauri/core/src/api.rs): the window hands each call the
// page makes to the API by its name and as the page sent it (src-tauri/src/forward.rs), and keeps a
// command only for what only a window has (src-tauri/src/surface.json). It watches every call the
// page makes, through a reload, and checks each is one or the other; that calls read and act, with
// JSON and with bytes, in and out; that a call sent twice under one name acts once; that what the
// app tells reaches the page; that a reply the page sends runs to its end through the API's sends
// and the page's channel; and that closing the window ends the app.
// Run it with the executable of the isolated QA build of scripts/native-interface-api.tauri.json
// (`npm run build`, then `npx tauri build --debug --no-bundle --config <it>`):
//   node scripts/interface-api-native-smoke.mjs <target>/debug/agent-studio.exe
// Everything else is its own: a desktop that never shows (hidden-desktop.mjs), a home folder that
// holds the app's data, Claude Code and Codex played by artifact-opens-cli-fixture.mjs, and no WSL
// distribution. It reads no account or chat of the user's.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { execFileSync } from 'node:child_process';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.interface-api-qa';
const built = resolve(process.argv[2] ?? '');
assert(built.endsWith('.exe') && existsSync(built), 'Name the executable of the QA build.');
const surface = (file) => JSON.parse(readFileSync(new URL(file, import.meta.url), 'utf8'));
const api = surface('../src-tauri/core/src/api/surface.json');
const own = surface('../src-tauri/src/surface.json');
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
async function until(what, check, ms = 30000) {
  for (const deadline = Date.now() + ms; ; await sleep(50)) {
    const found = await check();
    if (found) return found;
    assert(Date.now() < deadline, `Timed out: ${what}`);
  }
}

// The app keeps its data under the home folder, whose real path it checks as it starts.
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-interface-api-')));
const at = (...path) => join(root, ...path);
const local = at('home/AppData/Local');
const data = join(local, identifier);
for (const folder of ['app', 'cli', 'steps', 'home/Documents', 'home/AppData/Roaming'])
  await mkdir(at(folder), { recursive: true });
await mkdir(data, { recursive: true });
// The app runs each CLI's own updater a minute after it starts: none of these.
await writeFile(join(data, 'cli-updates.json'), '{"claude":false,"codex":false,"gemini":false}');
await copyFile(built, at('app/agent-studio.exe'));
// Windows looks beside the app first: a wsl.exe that knows no distribution.
await copyFile(process.execPath, at('app/wsl.exe'));
const fixture = JSON.stringify(new URL('artifact-opens-cli-fixture.mjs', import.meta.url).href);
for (const [name, entry] of [
  ['claude', '@anthropic-ai/claude-code'],
  ['codex', '@openai/codex'],
]) {
  const folder = at('cli/node_modules', entry);
  await mkdir(folder, { recursive: true });
  await writeFile(at('cli', `${name}.cmd`), '');
  await writeFile(join(folder, 'package.json'), JSON.stringify({ bin: { [name]: 'cli.mjs' } }));
  await writeFile(join(folder, 'cli.mjs'), `import { ${name} } from ${fixture};\nawait ${name}();`);
}
const tools = resolve(execFileSync('git', ['--exec-path'], { encoding: 'utf8' }).trim(), '../..');
const system = process.env.SystemRoot;
const env = Object.fromEntries(
  Object.entries(process.env).filter(
    ([name]) => !/^(path$|claude|anthropic|codex|openai|agent_studio)/i.test(name),
  ),
);
Object.assign(env, {
  PATH: [
    ...[at('cli'), dirname(process.execPath), resolve(tools, '../cmd')],
    ...[join(system, 'System32'), system],
  ].join(';'),
  HOME: at('home'),
  USERPROFILE: at('home'),
  LOCALAPPDATA: local,
  APPDATA: at('home/AppData/Roaming'),
  STUDIO_FIXTURE: at('steps'),
  // A debugging port of its own for the app's WebView2. Windows draws no GPU surface on a desktop
  // that never shows.
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
    '--remote-debugging-port=0 --disable-gpu --disable-features=CalculateNativeWinOcclusion',
});
const desktop = hiddenDesktop(env);
const app = await desktop.start(at('app/agent-studio.exe'), root);
const running = () => {
  try {
    const listed = execFileSync('tasklist', ['/FI', `PID eq ${app}`, '/NH'], { encoding: 'utf8' });
    return listed.includes(String(app));
  } catch {
    return false;
  }
};

// A 1x1 PNG, as an attached image.
const png = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=',
  'base64',
);
const checked = [];
// Each call the page made of its window, by name, as the window's IPC origin received it.
const calls = [];
let page, failure;
try {
  page = await until('the page', async () => {
    const port = join(data, 'EBWebView/DevToolsActivePort');
    if (existsSync(port))
      return nativePage(readFileSync(port, 'utf8').split('\n')[0], 'http://tauri.localhost/').catch(
        () => {},
      );
  });
  page.on('Network.requestWillBeSent', ({ request }) => {
    // Each call is preceded by its preflight, which carries nothing.
    if (request.method === 'OPTIONS') return;
    const command = /^http:\/\/ipc\.localhost\/([^?]+)/.exec(request.url)?.[1];
    if (command) calls.push(decodeURIComponent(command));
  });
  await page.cdp('Network.enable', { maxPostDataSize: 1 << 16 });
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  assert.equal(await page.invoke('plugin:app|identifier'), identifier);
  await page.quitOnClose();
  // Alerts would show and ring for whoever uses the computer.
  await page.invoke('set_desktop_notifications', { enabled: false, sound: false });
  // The page loads again with every call it makes watched, from its first: the window's connection
  // to the API outlives its page.
  await page.evaluate(() => location.reload());
  await sleep(500);
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke && !!document.body);
  checked.push('The window starts and its page loads again on the same connection');

  // Calls of the API's that read, and the window's own, answer: a refusal of their own, such as
  // importing before Connections are saved, is an answer too.
  const reads = [
    ['get_installation'],
    ['open_workspace'],
    ['unsynced_chats'],
    ['load_drafts'],
    ['live_runs'],
    ['live_account_updates'],
    ['background_work'],
    ['pc_state'],
    ['pc_settings'],
    ['pc_history'],
    ['resource_usage', { history: false, details: false }],
    ['sign_ins'],
    ['pending_workflow_calls'],
    ['cli_update_status'],
    ['workflow_file_names'],
    ['workflows_state'],
    ['shutdown_watch'],
    ['worktree_folder'],
    ['desktop_notification_settings'],
    ['list_import_sources'],
    ['app_session'],
    ['window_behavior'],
    ['app_update_status'],
    ['load_workspace'],
  ];
  for (const [command, args] of reads) {
    const answer = await page.evaluate(
      (command, args) =>
        window.__TAURI_INTERNALS__.invoke(command, args).then(
          () => 'ok',
          (error) => `failed: ${error}`,
        ),
      command,
      args ?? {},
    );
    assert.doesNotMatch(answer, /internal error|state|not found/i, `${command}: ${answer}`);
  }
  assert.equal(await page.invoke('app_syncs_chats'), true);
  checked.push(`${reads.length + 1} calls answer, the API's and the window's own`);
  // A call neither takes is refused, and one whose arguments the API cannot read says why.
  const refusal = (command, args) =>
    page.evaluate(
      (command, args) =>
        window.__TAURI_INTERNALS__.invoke(command, args).then(
          () => 'answered',
          (error) => String(error),
        ),
      command,
      args,
    );
  assert.match(await refusal('load_sync_state', {}), /not found/i);
  assert.match(await refusal('cancel_run', { runId: 7 }), /Invalid arguments for cancel_run/);
  checked.push('A call nobody takes is refused, and arguments the API cannot read say why');

  // Bytes in and out: an image goes to the store as the call's body and comes back as bytes.
  const stored = await page.evaluate(
    (bytes) => window.__TAURI_INTERNALS__.invoke('store_chat_image', new Uint8Array(bytes)),
    [...png],
  );
  assert.match(stored.hash, /^[0-9a-f]{64}$/);
  const read = await page.evaluate(
    (hash) =>
      window.__TAURI_INTERNALS__
        .invoke('read_chat_image', { hash })
        .then((answer) => [...new Uint8Array(answer)]),
    stored.hash,
  );
  assert.deepEqual(read, [...png]);
  checked.push('An image goes in as bytes and comes back as bytes');

  // A call that acts runs once for its name, however often it arrives: what this device keeps of
  // its interface, which the app writes before it answers (src-tauri/core/src/device_settings.rs).
  const named = (value, id) =>
    page.evaluate(
      (value, id) =>
        window.__TAURI_INTERNALS__.invoke(
          'change_device_settings',
          { changes: { 'agent-studio.interface-api-check': value } },
          { headers: { 'studio-call': id } },
        ),
      value,
      id,
    );
  const kept = () =>
    JSON.parse(readFileSync(join(data, 'device-settings.json'), 'utf8')).values[
      'agent-studio.interface-api-check'
    ];
  const id = crypto.randomUUID();
  await named('first', id);
  await named('second', id);
  assert.equal(kept(), 'first');
  await named('third', crypto.randomUUID());
  assert.equal(kept(), 'third');
  checked.push('A call that acts runs once for its name');

  // What the app tells reaches the page as Tauri's events.
  await page.evaluate(() => {
    window.__interfaceEvents = [];
    const internals = window.__TAURI_INTERNALS__;
    const handler = internals.transformCallback((event) =>
      window.__interfaceEvents.push(event.event),
    );
    return internals.invoke('plugin:event|listen', {
      event: 'studio-cli-update',
      target: { kind: 'Any' },
      handler,
    });
  });
  await page.invoke('set_cli_auto_update', { provider: 'codex', automatic: false });
  await page.waitFor(() => window.__interfaceEvents.includes('studio-cli-update'));
  checked.push('An event the app tells reaches the page');

  // A reply the page sends, through the API's sends and the page's channel, to its end.
  const workspace = () => page.invoke('load_workspace');
  await until('the CLIs', async () => (await workspace())?.fleet.connections.length, 60000);
  await page.waitFor(() => !document.body.innerText.includes('Checking this computer'));
  const enabled = (label) =>
    page.waitFor((label) => {
      const named = (b) => (b.getAttribute('aria-label') ?? b.innerText).trim() === label;
      return [...document.querySelectorAll('button')].find(named)?.disabled === false;
    }, label);
  await page.evaluate(() => {
    const input = document.querySelector('[aria-label="Message"]');
    input.value = 'Say hello';
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await enabled('Send message');
  await page.button('Send message');
  await until('the reply', async () => {
    const [chat] = (await workspace())?.conversations ?? [];
    const reply = chat?.messages?.at(-1);
    return reply?.role === 'assistant' && reply.status === 'complete';
  });
  await page.waitFor(() => document.body.innerText.includes('Nothing to do.'));
  assert(calls.includes('send_message'), 'the page did not ask the app to send');
  assert(calls.includes('follow_run'), 'the page did not follow the reply');
  checked.push('A reply the page sends runs to its end and shows in the chat');
  assert.deepEqual(
    await page.evaluate(() =>
      [...document.querySelectorAll('.error-banner')].map((banner) => banner.innerText),
    ),
    [],
  );

  // Every call the page made, from its reload on, was the API's or the window's own, or Tauri's.
  const known = new Set([...api.calls, ...own.calls, 'load_sync_state']);
  const others = [...new Set(calls)].filter(
    (name) => !known.has(name) && !name.startsWith('plugin:'),
  );
  assert.deepEqual(others, [], 'the page called the app otherwise');
  const distinct = new Set(calls.filter((name) => api.calls.includes(name)));
  checked.push(
    `The page made ${calls.length} calls, ${distinct.size} of the API's ${api.calls.length}, and none but the API's, its window's and Tauri's own`,
  );

  // Closing the window releases what the app runs, the chat's parked CLI included, and ends it.
  await page.button('Close window');
  await until('the app to end', () => !running(), 60000);
  checked.push('Closing the window releases the app\u2019s work and ends the app');
} catch (error) {
  failure = error;
} finally {
  page?.close();
  // It may end between the look and the kill.
  if (running())
    try {
      execFileSync('taskkill', ['/PID', String(app), '/T', '/F'], { stdio: 'ignore' });
    } catch {}
  desktop.close();
  await sleep(1000);
  await rm(root, { recursive: true, force: true }).catch(() => {});
}
for (const line of checked) console.log(`ok - ${line}`);
if (failure) {
  console.error(failure);
  process.exit(1);
}
process.exit(0);
