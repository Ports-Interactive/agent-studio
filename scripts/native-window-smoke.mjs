// Native check of the 2.0 window (docs/MIGRATION-2.0.md, ticket 2): a build of native/ with a QA
// identity runs on a Windows desktop of its own (hidden-desktop.mjs) and in a home of its own, so it
// neither shows on the user's screen nor touches their app, chats or logins. It opens on seeded
// chats, shows one, hides in the tray as its window closes, comes back for a second launch, builds
// its window again, and ends once told not to stay in the tray.
//
//   node scripts/native-window-smoke.mjs [--keep]   Builds first; --keep leaves the home and pictures.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { hiddenDesktop } from './hidden-desktop.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const root = resolve(import.meta.dirname, '..');
const identifier = 'com.vinicius.agentstudio.native-qa';
const qa = join(root, 'artifacts/native-window-qa');
const home = join(qa, 'home');
const data = join(home, 'AppData/Local', identifier);
const target = process.env.CARGO_TARGET_DIR ?? join(root, 'native/target');
const program = join(target, 'debug/agent-studio.exe').replaceAll('/', '\\');
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const pass = (check) => console.log(`ok - ${check}`);

export function build() {
  execFileSync('cargo', ['build', '--bin', 'agent-studio'], {
    cwd: join(root, 'native'),
    stdio: 'inherit',
    env: {
      ...process.env,
      TAURI_CONFIG: JSON.stringify({ identifier, productName: 'Agent Studio Native QA' }),
    },
  });
}

/** Writes chats into an app's data folder, in the files of its own version (workspace_file.rs). */
export function seedChats(data, count) {
  mkdirSync(join(data, 'chats'), { recursive: true });
  const titles = ['Fix the flaky relay test', 'Plan the release', 'Why the badge counts twice'];
  const at = (minutes) => new Date(Date.UTC(2026, 11, 20, 12) - minutes * 60_000).toISOString();
  const seeded = Array.from({ length: count }, (_, index) => ({
    id: `00000000-0000-4000-8000-${String(index).padStart(12, '0')}`,
    title: `${titles[index % 3]} ${index + 1}`,
    archived: index % 4 === 3,
    createdAt: at(index * 60 + 30),
    updatedAt: at(index * 60),
    messages: [],
  }));
  const chats = seeded.map((chat) => {
    const text = JSON.stringify(chat);
    const file = `${chat.id}.1.json`;
    writeFileSync(join(data, 'chats', file), text);
    return { id: chat.id, file, bytes: Buffer.byteLength(text) };
  });
  const list = { version: 4, saves: 1, chats, rest: {} };
  writeFileSync(join(data, 'workspace.json'), JSON.stringify(list));
  // The app leaves the user's CLIs alone, and tells them nothing.
  const off = (name, value) => writeFileSync(join(data, name), JSON.stringify(value));
  off('cli-updates.json', { claude: false, codex: false, gemini: false });
  off('desktop-notifications.json', { enabled: false, sound: false });
  return seeded;
}

function seed() {
  rmSync(home, { recursive: true, force: true });
  for (const folder of [data, join(home, 'AppData/Roaming'), join(qa, 'pictures')])
    mkdirSync(folder, { recursive: true });
  return seedChats(data, 60);
}

/** What the app may see of this computer: its own home, and no CLI, login or chat of the user's. */
function environment() {
  const env = {};
  for (const [name, value] of Object.entries(process.env))
    if (!/^(CLAUDE|ANTHROPIC|CODEX|AGENT_STUDIO|GEMINI|GOOGLE|WSLENV|TAURI)/i.test(name))
      env[name] = value;
  return {
    ...env,
    USERPROFILE: home,
    LOCALAPPDATA: join(home, 'AppData/Local'),
    APPDATA: join(home, 'AppData/Roaming'),
    PATH: `${process.env.SystemRoot}\\System32`,
  };
}

async function until(what, check, timeout = 20_000) {
  const deadline = Date.now() + timeout;
  for (;;) {
    const value = await check();
    if (value) return value;
    assert(Date.now() < deadline, `${what} never came`);
    await sleep(100);
  }
}

/** Where "Keep running in the system tray" is in the settings. */
const KEEP_RUNNING = [520, 251];

/** The window's scale, and how wide the edge is that resizes it, which its rectangle holds. */
function frame({ width }) {
  const scale = Math.floor(width / 1380 / 0.25) * 0.25;
  return { scale, left: Math.round((width - 1380 * scale) / 2) };
}

const running = (process) => {
  try {
    globalThis.process.kill(process, 0);
    return true;
  } catch {
    return false;
  }
};

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) await main();

async function main() {
  if (!process.argv.includes('--built')) build();
  seed();
  const desktop = hiddenDesktop(environment());
  const started = [];
  const start = async () => {
    const app = await desktop.start(program, home);
    started.push(app);
    return app;
  };
  try {
    const app = await start();
    const windows = async () =>
      (await desktop.windows(app)).filter(({ title }) => title === 'Agent Studio Native QA');
    const shown = () => windows().then((all) => all.find(({ visible }) => visible));
    const picture = async (name) => {
      await sleep(700);
      await desktop.picture((await shown()).window, join(qa, 'pictures', `${name}.png`));
    };
    /** Clicks at a place of the window, in the pixels a page at 100% would have it in. */
    const click = async (x, y) => {
      const { window, ...at } = await shown();
      const { scale, left } = frame(at);
      await desktop.click(Math.round(at.x + left + x * scale), Math.round(at.y + y * scale));
      await sleep(400);
      return window;
    };

    const opened = await until('The window', shown);
    await desktop.activate(opened.window);
    await sleep(1200);
    await picture('opened');
    pass(`the window opens on the chats, ${opened.width} by ${opened.height} pixels`);

    // The first chat, then the settings.
    await click(100, 113);
    await picture('chat');
    await click(34, 873);
    await picture('settings');
    pass('a chat and the settings open');

    // Closing keeps the app running, and another launch shows it again.
    await click(1380 - 23, 22);
    await until('The hidden window', async () => !(await shown()));
    assert(running(app), 'closing the window ended the app');
    pass('closing the window hides it and the app runs on');
    const second = await start();
    await until('The window again', shown);
    await until('The end of the second launch', () => !running(second));
    pass('another launch shows the window and ends');

    // Ctrl+R builds the window again, on what it showed.
    const before = (await shown()).window;
    await desktop.activate(before);
    await desktop.press(before, 0x52, [0x11, 0xa2]);
    const again = await until('The window built again', async () => {
      const now = await shown();
      return now && now.window !== before && now;
    });
    await until('The end of the old window', async () => (await windows()).length === 1);
    assert.deepEqual(
      [again.width, again.height, again.x, again.y],
      [opened.width, opened.height, opened.x, opened.y],
    );
    await picture('built-again');
    pass('Ctrl+R builds the window again where it was');
    const minutes = readdirSync(join(data, 'diagnostics')).filter((name) =>
      name.endsWith('windowMinutes.json'),
    );
    assert.equal(minutes.length, 1);
    const record = JSON.parse(readFileSync(join(data, 'diagnostics', minutes[0]), 'utf8'));
    assert.equal(record.reason, 'reload');
    pass(`its last minutes are kept, ${record.samples.length} moments`);

    // Told not to stay in the tray, the app ends with its window.
    await desktop.activate(again.window);
    await click(...KEEP_RUNNING);
    await until('The choice kept', () => {
      const file = join(data, 'tray.json');
      return existsSync(file) && JSON.parse(readFileSync(file, 'utf8')).closeToTray === false;
    });
    await picture('not-in-the-tray');
    await click(1380 - 23, 22);
    await until('The end of the app', () => !running(app));
    pass('without the tray, closing the window ends the app');
  } finally {
    for (const app of started) if (running(app)) process.kill(app);
    desktop.close();
    if (!process.argv.includes('--keep')) rmSync(home, { recursive: true, force: true });
  }
}
