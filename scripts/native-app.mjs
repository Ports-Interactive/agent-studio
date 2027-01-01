// What the checks of the real 2.0 app share (native-window-smoke.mjs, native-reply-smoke.mjs): a
// build of native/ with a QA identity, a home of its own with chats in it, and the app running on a
// Windows desktop nobody sees (hidden-desktop.mjs), read and used by what its window tells assistive
// technology. It neither shows on the user's screen nor touches their app, chats or logins. On a Mac,
// which has no such desktop, its window shows, and nothing else of the user's is touched either
// (mac-desktop.mjs).
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { macDesktop } from './mac-desktop.mjs';

const root = resolve(import.meta.dirname, '..');
export const onMac = process.platform === 'darwin';
/** Checks run beside each other under identities of their own: one app of each runs at a time. */
const own = process.env.NATIVE_QA ? `-${process.env.NATIVE_QA}` : '';
export const identifier = `com.vinicius.agentstudio.native-qa${own}`;
export const product = `Agent Studio Native QA${own}`;
export const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
export const pass = (check) => console.log(`ok - ${check}`);

const target = process.env.CARGO_TARGET_DIR ?? join(root, 'native/target');
/** `NATIVE_PROFILE=release` checks the app as it ships. */
const profile = process.env.NATIVE_PROFILE ?? 'dev';
const folder = profile === 'dev' ? 'debug' : profile;
const program = onMac
  ? join(target, folder, 'agent-studio')
  : join(target, folder, 'agent-studio.exe').replaceAll('/', '\\');

export function build() {
  execFileSync('cargo', ['build', '--profile', profile, '--bin', 'agent-studio'], {
    cwd: join(root, 'native'),
    stdio: 'inherit',
    env: { ...process.env, TAURI_CONFIG: JSON.stringify({ identifier, productName: product }) },
  });
}

/** What a workspace holds beside its chats before anything is connected. */
export const emptyWorkspace = {
  version: 3,
  fleet: { computers: [], environments: [], accounts: [], connections: [] },
  preferences: { lastProvider: 'claude', modelByProvider: {}, reasoningByProvider: {} },
};

/** Writes chats into an app's data folder, in the files of its own version (workspace_file.rs). */
export function writeWorkspace(data, conversations, rest = emptyWorkspace) {
  mkdirSync(join(data, 'chats'), { recursive: true });
  const chats = conversations.map((chat) => {
    const text = JSON.stringify(chat);
    const file = `${chat.id}.1.json`;
    writeFileSync(join(data, 'chats', file), text);
    return { id: chat.id, file, bytes: Buffer.byteLength(text) };
  });
  writeFileSync(
    join(data, 'workspace.json'),
    JSON.stringify({ version: 4, saves: 1, chats, rest }),
  );
  // The app leaves the user's CLIs alone, and tells them nothing: a check whose subject alerts are has
  // it turn those on.
  const off = (name, value) => writeFileSync(join(data, name), JSON.stringify(value));
  off('cli-updates.json', { claude: false, codex: false, gemini: false });
  off('desktop-notifications.json', { settings: { enabled: false, sound: false } });
}

/** How many alerts the app sent its user, by the receipts it keeps, shown or not (notifications.rs). */
export function alertsSent(data) {
  const { receipts = [] } = JSON.parse(
    readFileSync(join(data, 'desktop-notifications.json'), 'utf8'),
  );
  return receipts.length;
}

/** The name-based UUID of `name` in the namespace `space`, as the app makes them. */
export function namedId(space, name) {
  const named = createHash('sha1')
    .update(Buffer.from(space.replaceAll('-', ''), 'hex'))
    .update(name)
    .digest()
    .subarray(0, 16);
  named[6] = (named[6] & 0x0f) | 0x50;
  named[8] = (named[8] & 0x3f) | 0x80;
  return named.toString('hex').replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, '$1-$2-$3-$4-$5');
}

/** Keeps what the call `tool` of the reply `run` returned, text and PNG files, as the app has it (tool_output.rs). */
export function keepResult(data, { run, tool, conversation, stdout = '', pictures = [] }) {
  const folder = join(data, 'tool-output', run);
  const key = namedId('6d1f1c8e-52a4-4f0e-9a4b-7c1e2d3f4a5b', tool);
  mkdirSync(join(folder, key), { recursive: true });
  writeFileSync(join(folder, key, 'stdout.txt'), stdout);
  const images = pictures.map((picture, index) => {
    const file = `image-${index}.png`;
    writeFileSync(join(folder, key, file), picture);
    const size = { width: picture.readUInt32BE(16), height: picture.readUInt32BE(20) };
    return { file, mediaType: 'image/png', bytes: picture.length, ...size };
  });
  writeFileSync(
    join(folder, key, 'meta.json'),
    JSON.stringify({ version: 2, toolId: tool, images }),
  );
  const manifest = { conversationId: conversation, createdAt: Date.now(), bytes: stdout.length };
  writeFileSync(join(folder, 'run.json'), JSON.stringify(manifest));
}

/** Seeds `count` chats that hold no message, after `others`. */
export function seedChats(data, count, others = []) {
  const titles = ['Fix the flaky relay test', 'Plan the release', 'Why the badge counts twice'];
  const at = (minutes) => new Date(Date.UTC(2026, 11, 20, 12) - minutes * 60_000).toISOString();
  const settings = { provider: 'codex', model: '', reasoning: '', instructions: '' };
  const seeded = Array.from({ length: count }, (_, index) => ({
    id: `00000000-0000-4000-8000-${String(index).padStart(12, '0')}`,
    title: `${titles[index % 3]} ${index + 1}`,
    settings,
    archived: index % 4 === 3,
    createdAt: at(index * 60 + 30),
    updatedAt: at(index * 60),
    messages: [],
  }));
  writeWorkspace(data, [...others, ...seeded]);
  return seeded;
}

/** An empty home in `folder`, and where the app keeps its data in it. */
export function freshHome(folder) {
  const home = join(folder, 'home');
  const data = join(home, onMac ? 'Library/Application Support' : 'AppData/Local', identifier);
  rmSync(home, { recursive: true, force: true });
  const beside = onMac ? [] : [join(home, 'AppData/Roaming')];
  for (const made of [data, ...beside, join(folder, 'pictures')])
    mkdirSync(made, { recursive: true });
  return { home, data };
}

/** What a check on a Mac asks `security`, about the keychain of the home `home` alone. */
const ofKeychain = (home, ...args) =>
  execFileSync('/usr/bin/security', args, { env: { HOME: home }, encoding: 'utf8' });

/**
 * Has what the app in this home keeps secret, as its relay's key, stay out of what the user keeps. A Mac's home gets a
 * keychain of its own, without which macOS would ask for a password to make one. Windows has one store for all:
 * `forgetPairing` takes out what the app put there.
 */
export function ownSecrets(home) {
  if (!onMac) return;
  // By any name but the login keychain's: for that one, wherever it lies, macOS tries a password on the user's account.
  const keychain = join(home, 'Library/Keychains/check.keychain-db');
  // Without the folder of its choice `security` says nothing and makes none.
  for (const folder of ['Keychains', 'Preferences'])
    mkdirSync(join(home, 'Library', folder), { recursive: true });
  ofKeychain(home, 'create-keychain', '-p', 'check', keychain);
  ofKeychain(home, 'set-keychain-settings', keychain);
  for (const choice of ['list-keychains', 'default-keychain'])
    ofKeychain(home, choice, '-d', 'user', '-s', keychain);
  ofKeychain(home, 'unlock-keychain', '-p', 'check', keychain);
  assert(ofKeychain(home, 'default-keychain').includes(keychain), 'The home has no keychain.');
}

/** A relay of a check's own, empty and with a new key, whose data lie in `home`. */
export async function ownRelay(home, options = {}) {
  const directory = join(home, 'relay');
  rmSync(directory, { recursive: true, force: true });
  mkdirSync(directory, { recursive: true });
  const key = randomUUID() + randomUUID();
  // Only the checks that have one read the whole relay for it.
  const { createRelay } = await import('../relay/server.ts');
  const relay = createRelay({ token: key, directory, ...options });
  let answered = 0;
  relay.on('request', ({ headers }, response) => {
    const knows = headers.authorization === `Bearer ${key}`;
    response.on('finish', () => (answered += knows && response.statusCode < 400));
  });
  await new Promise((listening) => relay.listen(0, '127.0.0.1', listening));
  return {
    url: `http://127.0.0.1:${relay.address().port}`,
    key,
    /** How many requests of whoever has the key it answered until now. */
    answered: () => answered,
    close: () => {
      relay.closeAllConnections();
      relay.close();
    },
  };
}

/** Joins a relay in the window of `windowOf`, as its user does: by its address and the key of the workspace. */
export async function joinRelay(window, { url, key }) {
  await window.settings('Sync and data');
  await window.click('Button', 'Set up');
  await window.click('Edit', 'Address of your relay');
  await window.type(url);
  await window.click('Edit', 'Key of the workspace');
  await window.type(key);
  await window.click('Button', 'Pair');
  await window.find('Button', 'Disconnect');
}

/** Under which name the app of `identity` with its data in `data` keeps its relay's key (relay/credentials.rs). */
const keyName = (data, identity) =>
  `${identity}/relay/${JSON.parse(readFileSync(join(data, 'installation.json'), 'utf8')).id}`;

/** Changes what Windows keeps under a name: a pairing in it, or nothing where there is none. */
function inCredentialManager(target, pairing) {
  const script = `
$asked = [Console]::In.ReadToEnd() | ConvertFrom-Json
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Kept {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct Credential {
    public uint Flags, Type; public string Target, Comment; public long Written; public uint Size;
    public IntPtr Blob; public uint Persist, Count; public IntPtr Attributes; public string Alias, User;
  }
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CredWriteW(ref Credential credential, uint flags);
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode)]
  public static extern bool CredDeleteW(string target, uint type, uint flags);
  public static void Save(string target, string secret) {
    byte[] bytes = System.Text.Encoding.UTF8.GetBytes(secret);
    IntPtr blob = Marshal.AllocHGlobal(bytes.Length);
    Marshal.Copy(bytes, 0, blob, bytes.Length);
    // Type 1 is a program's own, and Persist 1 ends it with the user's session at the latest.
    Credential kept = new Credential {
      Type = 1, Target = target, User = "Agent Studio relay", Blob = blob,
      Size = (uint)bytes.Length, Persist = 1
    };
    if (!CredWriteW(ref kept, 0)) throw new System.ComponentModel.Win32Exception();
  }
}
'@
if ($asked.secret) { [Kept]::Save($asked.target, $asked.secret) }
else { [void][Kept]::CredDeleteW($asked.target, 1, 0) }`;
  const shell = join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe');
  const input = JSON.stringify({ target, secret: pairing && JSON.stringify(pairing) });
  execFileSync(shell, ['-NoProfile', '-NonInteractive', '-Command', script], {
    input,
    windowsHide: true,
  });
}

/** Keeps a pairing with a relay where the app looks for it as it starts, on Windows alone. */
export const keepPairing = (data, pairing) =>
  inCredentialManager(keyName(data, identifier), pairing);

/** Takes out the pairing that the app kept, unless it lies in the home itself, as on a Mac. */
export function forgetPairing(data, identity = identifier) {
  if (!onMac && existsSync(join(data, 'installation.json')))
    inCredentialManager(keyName(data, identity));
}

/**
 * Removes the home of a check whose apps were ended, unless it is to be kept. The browser of an app
 * holds its files a moment longer than the app is there, and what cannot be removed by then the next
 * check begins by removing.
 */
export async function leaveHome(home) {
  if (process.argv.includes('--keep')) return;
  for (let turn = 0; turn < 40; turn++)
    try {
      return rmSync(home, { recursive: true, force: true });
    } catch {
      await sleep(250);
    }
  console.log(`note - something still holds ${home}`);
}

/**
 * Fails where the app would write into the settings of a Claude configuration by itself, which are their
 * owner's: it adds how long chats are kept to those that say nothing of it.
 */
export function saysHowLongChatsAreKept(config) {
  const own = join(config, 'settings.json');
  const says =
    existsSync(own) && Number.isFinite(JSON.parse(readFileSync(own, 'utf8')).cleanupPeriodDays);
  assert(
    says,
    `${config} says nothing of how long chats are kept, and the app would add that: start Agent Studio with it first`,
  );
}

/** What the app may see of this computer: its own home, and no CLI, login or chat of the user's. */
export function environment(home, more) {
  const env = {};
  for (const [name, value] of Object.entries(process.env))
    if (!/^(CLAUDE|ANTHROPIC|CODEX|AGENT_STUDIO|GEMINI|GOOGLE|WSLENV|TAURI|DYLD)/i.test(name))
      env[name] = value;
  if (onMac) return { ...env, HOME: home, PATH: '/usr/bin:/bin:/usr/sbin:/sbin', ...more };
  return {
    ...env,
    USERPROFILE: home,
    LOCALAPPDATA: join(home, 'AppData/Local'),
    APPDATA: join(home, 'AppData/Roaming'),
    PATH: `${process.env.SystemRoot}\\System32`,
    ...more,
  };
}

/**
 * What `check` answers once it answers something. The time it has is for what hangs alone: of 150 starts on a
 * computer that built for other chats most took half a second, and one 16.
 */
export async function until(what, check, timeout = 120_000) {
  const deadline = Date.now() + timeout;
  for (;;) {
    const value = await check();
    if (value) return value;
    assert(Date.now() < deadline, `${what} never came`);
    await sleep(100);
  }
}

export const running = (id) => {
  try {
    process.kill(id, 0);
    return true;
  } catch {
    return false;
  }
};

/** The desktop the app runs on, with its home. `close` ends every app started there. */
export function stage(home, more = {}) {
  const desktop = (onMac ? macDesktop : hiddenDesktop)(environment(home, more));
  const started = [];
  return {
    desktop,
    /** Starts the app, or has another launch of it ask the running one to show. */
    start: async () => {
      // It waits for another app of its name to end, whose window it can't see from this desktop (instance.rs).
      if (!onMac && !started.some(running))
        assert(
          !(await desktop.held(`${identifier}-sim`)),
          `Another build named ${identifier} runs, as one of another chat may. Build and check yours with ` +
            'NATIVE_QA=<one word>, which gives it a name of its own.',
        );
      const app = await desktop.start(program, home);
      started.push(app);
      return app;
    },
    close: () => {
      for (const app of started) if (running(app)) process.kill(app);
      desktop.close();
    },
  };
}

/** The app's window of this `title`, read and used as a person with a screen reader does. */
export function windowOf(desktop, app, title = product) {
  const all = async () => (await desktop.windows(app)).filter((window) => window.title === title);
  const shown = async () => (await all()).find(({ visible }) => visible);
  /** The parts with this role and name, each a pattern or the whole of it, in reading order. */
  const parts = async (role, name) => {
    const window = await shown();
    const told = window ? await desktop.parts(window.window) : [];
    const is = (wanted, text) => (wanted instanceof RegExp ? wanted.test(text) : wanted === text);
    return told.filter(
      (part) => is(role, part.role) && (name === undefined || is(name, part.name)),
    );
  };
  /** The first part of that role and name that can be pressed, once it is there. */
  const find = (role, name, timeout) =>
    until(
      `${role} ${name}`,
      async () => (await parts(role, name)).find(({ width, enabled }) => width && enabled),
      timeout,
    );
  /** The page of Settings by that name, out of its list: what stands around that may have a button of the same name. */
  const settings = async (name) => {
    // Where they show already, as after a start that came back to them, their button leaves them.
    if (!(await parts('Button', 'Sync and data')).length) await click('Button', 'Settings');
    await find('Button', 'Sync and data');
    const inList = () =>
      until(`${name} in the list of Settings`, async () => {
        const told = await parts(/./);
        const list = told.slice(told.findIndex((part) => part.name === 'Find a setting'));
        return list.find((part) => part.role === 'Button' && part.name === name && part.width);
      });
    // It is longer than a small screen is high.
    await press(await sighted(inList, 0.1));
  };
  /** One of the lists of the sidebar, as Chats or History, in whose place that of Settings may stand. */
  const list = async (name) => {
    const own = new RegExp(`^${name}`);
    // Either is there a moment after the window.
    const [back] = await until(`${name} or the list of Settings`, async () => {
      const settings = await parts('Button', /^Settings, back,/);
      return (settings.length || (await parts('TabItem', own)).length) && settings;
    });
    if (back) await press(back);
    await click('TabItem', own);
  };
  /** The process whose windows alone may be clicked, if any one's. */
  let only = 0;
  const press = async ({ x, y, width, height }) => {
    await desktop.click(Math.round(x + width / 2), Math.round(y + height / 2), only);
    await sleep(250);
  };
  /**
   * Brings what `found` finds into view as a person does, by the wheel, with the pointer `along` so much of the
   * window's width, and tells where it lies then.
   */
  const sighted = async (found, along) => {
    for (let turn = 0; ; turn++) {
      const part = await found();
      const { x, y, width, height } = await shown();
      const [top, bottom] = [y + height * 0.1, y + height * 0.9];
      const middle = part.y + part.height / 2;
      if (turn === 60 || (middle > top && middle < bottom)) {
        // Where it lies once the page, which glides, has come to rest.
        for (let last = part; ;) {
          await sleep(150);
          const now = await found();
          if (now.y === last.y) return now;
          last = now;
        }
      }
      await desktop.wheel(
        Math.round(x + width * along),
        Math.round(y + height / 2),
        middle > bottom ? -3 : 3,
      );
      await sleep(350);
    }
  };
  /** A part of the page shown, brought into view. */
  const reach = (role, name) => sighted(() => find(role, name), 0.6);
  /** Takes what lies at a point of the screen along by so many pixels, and lets go of it after `meanwhile`. */
  const drag = async ([x, y], [right, down], meanwhile = async () => {}) => {
    await desktop.take(x, y, app);
    try {
      await desktop.move(x + right, y + down, 12);
      await sleep(250);
      await meanwhile();
    } finally {
      await desktop.drop();
    }
    await sleep(250);
  };
  /** Clicks the middle of a part. */
  const click = async (role, name) => {
    const part = await find(role, name);
    await press(part);
    return part;
  };
  return {
    all,
    shown,
    parts,
    find,
    reach,
    press,
    click,
    drag,
    settings,
    list,
    /** Has a click fail from here on where another program's window lies: for a check over the user's own files. */
    onlyIts: () => {
      only = app;
    },
    /** Opens a chat of History, where a start of the app moves them. */
    openChat: async (title) => {
      await list('History');
      await click('Button', new RegExp(`^${title}`));
    },
    /** Types into what has the keyboard. */
    type: async (text) => desktop.type((await shown()).window, text, 8),
    /** Presses a key by its virtual code, with others held. */
    key: async (key, held) => desktop.press((await shown()).window, key, held),
    activate: async () => desktop.activate((await shown()).window),
    picture: async (path) => {
      await sleep(700);
      await desktop.picture((await shown()).window, path);
    },
    /** The colors it shows at points of the screen. */
    colors: async (points) => desktop.colors((await shown()).window, points),
  };
}
