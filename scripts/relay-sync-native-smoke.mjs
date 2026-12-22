// Opt-in check, in a real build, of the app syncing the chats with the relay itself
// (docs/RUST-MIGRATION.md, ticket 3; src-tauri/core/src/relay_sync.rs): a chat another device puts
// on the relay reaches the window, chats keep syncing while no page runs in the window at all, and
// what the window changes reaches the relay.
//
//   npm run build
//   CARGO_TARGET_DIR=<scratch> npx tauri build --debug --no-bundle --config scripts/native-relay-sync.tauri.json
//   node scripts/relay-sync-native-smoke.mjs <that agent-studio.exe>
//
// Everything is its own: a relay started here, a desktop that never shows (hidden-desktop.mjs), a
// home folder that holds the app's data and goes with the run, no CLI and no WSL distribution, so
// it runs no agent and signs in nowhere. RELAY_SYNC_QA_KEEP=1 leaves that home folder.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server.ts';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.relay-sync-qa';
const built = resolve(process.argv[2] ?? '');
assert(built.endsWith('.exe') && existsSync(built), 'Name the executable of the QA build.');
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const started = Date.now();
const log = (text) => console.log(`[${((Date.now() - started) / 1000).toFixed(1)}s] ${text}`);
async function until(what, check, ms = 60_000) {
  for (const deadline = Date.now() + ms; ; await sleep(250)) {
    const found = await check();
    if (found) return found;
    assert(Date.now() < deadline, `Timed out: ${what}`);
  }
}

// The relay, and another device speaking to it as the Viewer would.
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-relay-sync-')));
const at = (...path) => join(root, ...path);
await mkdir(at('relay'), { recursive: true });
const token = crypto.randomUUID() + crypto.randomUUID();
const server = createRelay({ token, directory: at('relay'), webDirectory: resolve('build') });
await new Promise((ready) => server.listen(0, '127.0.0.1', ready));
const url = `http://127.0.0.1:${server.address().port}`;
const phone = crypto.randomUUID();
const relay = async (method, path, body) => {
  const response = await fetch(`${url}/${path}`, {
    method,
    headers: {
      authorization: `Bearer ${token}`,
      'x-environment-id': phone,
      'x-studio-images': '1',
      'content-type': 'application/json',
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  return { status: response.status, body: await response.json() };
};
// Where the phone's chats are: this computer's own Standalone folder, once the app says which.
let place = { computerId: crypto.randomUUID(), environmentId: crypto.randomUUID(), path: '' };
const chat = (title) => ({
  id: crypto.randomUUID(),
  title,
  titleStatus: 'fallback',
  createdAt: new Date().toISOString(),
  updatedAt: new Date().toISOString(),
  settings: { provider: 'codex', model: '', reasoning: '', instructions: '' },
  location: place,
  messages: [
    {
      id: crypto.randomUUID(),
      role: 'user',
      blocks: [{ type: 'markdown', text: `${title}: a message from the phone.` }],
      status: 'complete',
      createdAt: new Date().toISOString(),
    },
  ],
});
/** Puts chats on the relay as another device does, retrying when one came first. */
async function upload(chats) {
  for (;;) {
    const { revision } = (await relay('GET', 'v1/state/revision')).body;
    const answer = await relay('POST', 'v1/state/patch', { revision, upsert: chats });
    if (answer.status === 200) return;
    assert.equal(answer.status, 409, JSON.stringify(answer.body));
  }
}
const relayChats = async () => {
  const { chats } = (await relay('GET', 'v1/state/manifest')).body;
  return new Set(Object.keys(chats));
};

// The app's own home, as light-chats-native-smoke.mjs makes it.
const local = at('home/AppData/Local');
const data = join(local, identifier);
for (const folder of ['app', 'home/Documents', 'home/AppData/Roaming'])
  await mkdir(at(folder), { recursive: true });
await mkdir(data, { recursive: true });
await copyFile(built, at('app/agent-studio.exe'));
await copyFile(process.execPath, at('app/wsl.exe'));
writeFileSync(join(data, 'tray.json'), JSON.stringify({ closeToTray: false }));
writeFileSync(
  join(data, 'cli-updates.json'),
  JSON.stringify({ claude: false, codex: false, gemini: false }),
);
const system = process.env.SystemRoot;
const env = Object.fromEntries(
  Object.entries(process.env).filter(
    ([name]) => !/^(path$|claude|anthropic|codex|openai|agent_studio)/i.test(name),
  ),
);
Object.assign(env, {
  PATH: [join(system, 'System32'), system].join(';'),
  HOME: at('home'),
  USERPROFILE: at('home'),
  LOCALAPPDATA: local,
  APPDATA: at('home/AppData/Roaming'),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
    '--remote-debugging-port=0 --disable-gpu --disable-features=CalculateNativeWinOcclusion',
});
/** The chats the app saved, by id, read from its own files. */
function saved() {
  const file = join(data, 'workspace.json');
  if (!existsSync(file)) return new Map();
  const list = JSON.parse(readFileSync(file, 'utf8'));
  if (list.version !== 4) return new Map();
  const chats = new Map();
  for (const entry of list.chats) {
    try {
      chats.set(entry.id, JSON.parse(readFileSync(join(data, 'chats', entry.file), 'utf8')));
    } catch {
      // Replaced by a save meanwhile: read again with the next look.
    }
  }
  return chats;
}

const desktop = hiddenDesktop(env);
const report = { checkedAt: new Date().toISOString() };
let page, failure;
try {
  await desktop.start(at('app/agent-studio.exe'), root);
  const port = () =>
    until('the debugging port', () => {
      const file = join(data, 'EBWebView/DevToolsActivePort');
      return existsSync(file) && readFileSync(file, 'utf8').split('\n')[0];
    });
  const attach = async () =>
    until('the page', async () =>
      nativePage(await port(), 'http://tauri.localhost/').catch(() => undefined),
    );
  page = await attach();
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  assert.equal(await page.invoke('plugin:app|identifier'), identifier);
  await page.quitOnClose();
  await page.invoke('set_desktop_notifications', { enabled: false, sound: false });
  const loaded = () =>
    page.evaluate(
      () => document.querySelector('[aria-label="New conversation"]')?.disabled === false,
    );
  await until('the workspace', loaded);
  const installation = await page.invoke('get_installation');
  place = { computerId: installation.computerId, environmentId: installation.id, path: '' };
  // What the page asks of the app, pairing included: each call is a request to the app's ipc
  // origin, watched again on each page the window loads.
  const calls = [];
  const named = [];
  const watchCalls = async () => {
    const watched = page;
    watched.on('Network.requestWillBeSent', ({ requestId, request }) => {
      // Each call is preceded by its preflight, which carries nothing.
      if (request.method === 'OPTIONS') return;
      const command = /^http:\/\/ipc\.localhost\/([^?]+)/.exec(request.url)?.[1];
      if (!command) return;
      const name = decodeURIComponent(command);
      if (name !== 'relay_request') return void calls.push(name);
      // A call that carries conversations sends its arguments as bytes (src/lib/chat-bytes.ts),
      // and one too large to come with the event is asked for.
      const inline =
        request.postData ??
        (request.postDataEntries ?? [])
          .map((entry) => Buffer.from(entry.bytes ?? '', 'base64').toString('utf8'))
          .join('');
      const at = calls.push(name) - 1;
      const path = (body) => /"path":"([^"]+)"/.exec(body)?.[1];
      if (path(inline)) calls[at] = `${name} ${path(inline)}`;
      else
        named.push(
          watched
            .cdp('Network.getRequestPostData', { requestId })
            .then(({ postData }) => (calls[at] = `${name} ${path(postData) ?? '?'}`))
            .catch(() => (calls[at] = `${name} ?`)),
        );
    });
    await watched.cdp('Network.enable', { maxPostDataSize: 1 << 20 });
  };
  await watchCalls();

  // Paired as the user pairs, in Connections.
  await page.button('Connections');
  await page.waitFor(() =>
    [...document.querySelectorAll('button')].some((b) => b.innerText.trim() === 'Set up sync'),
  );
  await page.button('Set up sync');
  await page.evaluate(
    (url, token) => {
      const fill = (label, value) => {
        const input = document.querySelector(`input[aria-label="${label}"]`);
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(input, value);
        input.dispatchEvent(new Event('input', { bubbles: true }));
      };
      fill('Relay URL', url);
      fill('Relay pairing key', token);
    },
    url,
    token,
  );
  await page.button('Pair & sync');
  await until('the first sync', () => page.evaluate(() => /Synced /.test(document.body.innerText)));
  assert.equal(await page.invoke('app_syncs_chats'), true, 'the app syncs the chats itself');
  const outcome = await page.invoke('relay_sync', { urgent: false });
  assert.equal(typeof outcome?.left, 'number', 'its poll answers');
  report.appSyncs = true;
  log('paired; the app syncs');
  await page.button('Close').catch(() => {});

  // A chat another device made reaches the window.
  const first = chat('Phone QA one');
  await upload([first]);
  await until('the phone’s chat in the window', () =>
    page.evaluate((title) => document.body.innerText.includes(title), first.title),
  );
  assert(saved().has(first.id), 'the app saved the phone’s chat');
  log('a chat from the phone shows');

  // No page in the window: chats sync all the same.
  await page.cdp('Page.navigate', { url: 'about:blank' });
  page.close();
  const second = chat('Phone QA two');
  await upload([
    second,
    { ...first, title: 'Phone QA one, renamed', updatedAt: new Date().toISOString() },
  ]);
  const withoutWindow = Date.now();
  await until(
    'the app’s own sync with no page',
    () => {
      const chats = saved();
      return chats.has(second.id) && chats.get(first.id)?.title === 'Phone QA one, renamed';
    },
    30_000,
  );
  report.syncedWithoutPageMs = Date.now() - withoutWindow;
  log(`synced with no page in the window, ${report.syncedWithoutPageMs} ms after the upload`);

  // The window again, which shows what the app took in meanwhile.
  const blank = await until('the empty page', async () =>
    nativePage(await port(), 'about:blank').catch(() => undefined),
  );
  await blank.cdp('Page.navigate', { url: 'http://tauri.localhost/' });
  blank.close();
  page = await attach();
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  await until('the workspace again', loaded);
  await until('both chats in the window', () =>
    page.evaluate(
      () =>
        document.body.innerText.includes('Phone QA two') &&
        document.body.innerText.includes('Phone QA one, renamed'),
    ),
  );
  await watchCalls();
  log('the window shows what synced while it had no page');

  // What the window changes reaches the relay: a pin, and a deletion.
  const rowOf = (title) =>
    page.evaluate((title) => {
      const row = [...document.querySelectorAll('.conversation-item')].find((item) =>
        item.innerText.includes(title),
      );
      if (!row) throw new Error(`No row for ${title}`);
      row.dispatchEvent(
        new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2 }),
      );
    }, title);
  const menuItem = (name) =>
    page.evaluate((name) => {
      const item = [...document.querySelectorAll('[role="menuitem"]')].find(
        (el) => el.innerText.trim() === name,
      );
      if (!item) throw new Error(`No menu item ${name}`);
      item.click();
    }, name);
  await rowOf('Phone QA two');
  await until('its menu', () =>
    page.evaluate(() => document.querySelectorAll('[role="menuitem"]').length > 0),
  );
  await menuItem('Pin');
  await until('the pin on the relay', async () => {
    const { meta } = (await relay('GET', 'v1/state/meta')).body;
    return (meta.pins ?? []).some((pin) => pin.conversationId === second.id);
  });
  log('a pin made in the window reached the relay');
  await rowOf('Phone QA one, renamed');
  await until('its menu', () =>
    page.evaluate(() => document.querySelectorAll('[role="menuitem"]').length > 0),
  );
  await menuItem('Delete conversation');
  await until('the confirmation', () =>
    page.evaluate(() => !!document.getElementById('delete-title')),
  );
  await page.evaluate(() => {
    const dialog = document
      .getElementById('delete-title')
      .closest('[role="dialog"], dialog, .dialog');
    const confirm = [...(dialog ?? document).querySelectorAll('button')].find(
      (b) => b.innerText.trim() === 'Delete conversation',
    );
    if (!confirm) throw new Error('No confirmation button');
    confirm.click();
  });
  await until('the deletion on the relay', async () => !(await relayChats()).has(first.id));
  assert((await relayChats()).has(second.id), 'the other chat stays');
  log('a deletion made in the window reached the relay');

  // The window synced nothing itself: no read or write of the relay's chats or the checkpoint.
  const polls = calls.filter((call) => call === 'relay_sync').length;
  await until(
    'a poll of the window',
    () => calls.filter((call) => call === 'relay_sync').length > polls,
    15_000,
  );
  await Promise.all(named);
  assert(!calls.includes('relay_request ?'), 'every relay call is named');
  const own = calls.filter(
    (call) =>
      /sync_state|^unsynced_chats$/.test(call) ||
      /^relay_request v1\/state(\?|\/(manifest|chats|patch|meta)|$)/.test(call),
  );
  assert.deepEqual(own, [], 'the window left the sync to its app');
  assert(calls.includes('relay_sync'), 'the window asked the app to sync');
  report.windowCalls = [...new Set(calls)].sort();
  assert.deepEqual(page.errors, []);
  report.passed = true;
  log('PASS');
} catch (error) {
  failure = error;
} finally {
  try {
    await page?.invoke('set_close_to_tray', { enabled: false }).catch(() => {});
    await page?.button('Close window').catch(() => {});
  } catch {
    // The app ends with its desktop.
  }
  await sleep(2000);
  desktop.close();
  server.close();
  // The pairing the app saved for its QA identity, in Windows' credentials.
  try {
    const listed = execFileSync('cmdkey', ['/list'], { encoding: 'utf8', windowsHide: true });
    for (const [, target] of listed.matchAll(
      new RegExp(`target=(${identifier.replace(/\./g, '\\.')}/relay/[0-9a-f-]+)`, 'g'),
    ))
      execFileSync('cmdkey', [`/delete:${target}`], { windowsHide: true });
  } catch {
    // Left in Windows' credentials, under the QA identifier alone.
  }
  await mkdir(resolve('artifacts'), { recursive: true });
  writeFileSync(
    resolve('artifacts', 'relay-sync-native-result.json'),
    JSON.stringify({ ...report, failure: failure && String(failure) }, null, 2),
  );
  if (!process.env.RELAY_SYNC_QA_KEEP)
    await rm(root, { recursive: true, force: true }).catch(() => {});
}
if (failure) throw failure;
process.exit(0);
