// Native check that 1.x updates itself to 2.0 and 2.0 to what follows it, with an isolated QA
// identity. It installs a 1.x release of "Agent Studio Update QA" that
// scripts/updates-native-smoke.mjs built, gives it chats, and publishes signed builds of the native
// app to its feed: 1.x downloads 2.0 and restarts into it, the native window opens on the same
// chats, joins a relay started here, updates itself by Restart to update, is on that relay without
// being asked for its key again, and installs the next one as it closes idle. Then the 1.x release
// is installed over it, as one who goes back does, and opens on the chats and the relay again. On Windows
// an update's installer then finds that app open, as one who opened it again has it, and another program
// that holds its file: it asks, and does what is answered (src-tauri/installer-hooks.nsh). The
// native window is read and pressed as a screen reader does. On Windows all of it goes on on a desktop nobody sees
// (hidden-desktop.mjs), the installers and what they start again too. On a Mac the windows show on
// the screen for these five minutes (mac-desktop.mjs), and nobody should use it then.
//
// The QA app has its own identifier, product name, executable name and key, so its installers can
// never close or replace the regular Agent Studio.
//
//   npm run build && node scripts/updates-native-smoke.mjs --build 0.2.0
//                                             Once, for the 1.x package and the QA key.
//   node scripts/native-updates-smoke.mjs     [--build] only builds the native packages. On a Mac
//                                             [--in /Applications] has the app where its user would
//                                             have it, instead of in a folder of the check's own.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { macDesktop } from './mac-desktop.mjs';
import { pack } from './native-package.mjs';
import { nativePage } from './native-page.mjs';
import {
  environment,
  forgetPairing,
  joinRelay,
  onMac,
  ownRelay,
  ownSecrets,
  pass,
  running as isRunning,
  seedChats,
  sleep,
  windowOf,
} from './native-app.mjs';

if (process.platform !== 'win32' && !onMac) throw new Error('This check needs Windows or a Mac.');
const root = resolve(import.meta.dirname, '..');
const earlier = join(root, 'artifacts/updates-qa');
const qa = join(root, 'artifacts/native-updates-qa');
const packages = join(qa, 'packages');
const product = 'Agent Studio Update QA';
const binary = 'agent-studio-update-qa';
const identifier = 'com.vinicius.agentstudio.update-qa';
const port = 1471;
const feed = '/releases/latest/download/latest.json';
const versions = ['0.3.0', '0.3.1', '0.3.2'];

async function until(what, check, timeout = 90_000) {
  const deadline = Date.now() + timeout;
  for (;;) {
    let value;
    try {
      value = await check();
    } catch {
      // The app may be restarting.
    }
    if (value) return value;
    assert(Date.now() < deadline, `${what} never came`);
    await sleep(500);
  }
}

/** The app as Windows installs it, for its user, by the NSIS installers. */
function onWindows() {
  const folder = join(process.env.LOCALAPPDATA, product);
  const executable = join(folder, `${binary}.exe`);
  const powershell = (command) =>
    execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', command], {
      encoding: 'utf8',
    }).trim();
  /** The QA app's processes, by the path of its own program. */
  const running = () =>
    powershell(
      `@(Get-CimInstance Win32_Process -Filter "Name='${binary}.exe'" | Where-Object { $_.ExecutablePath -eq '${executable}' }).ProcessId -join ','`,
    )
      .split(',')
      .filter(Boolean)
      .map(Number);
  // Its folders are the real ones, where the installers look, and it hears of no agent this runs in.
  const env = Object.entries(process.env).filter(
    ([name]) => !/^(CLAUDE|ANTHROPIC|CODEX)/i.test(name),
  );
  const installed = () =>
    powershell(
      `(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*' -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -eq '${product}' }).DisplayVersion`,
    ) || undefined;
  let desktop;
  const installers = [];
  return {
    bundles: 'nsis',
    targets: ['windows-x86_64', 'windows-x86_64-nsis'],
    package: (version) => `${binary}_${version}_x64-setup.exe`,
    built: (version) => `nsis/${product}_${version}_x64-setup.exe`,
    data: join(process.env.LOCALAPPDATA, identifier),
    relay: qa,
    running,
    installed,
    desktop: () => (desktop = hiddenDesktop(Object.fromEntries(env))),
    install: (setup) => execFileSync(setup, ['/S', '/NS']),
    start: () => desktop.start(executable, dirname(executable)),
    /**
     * Runs an update's installer as the app does, and presses `key` in its question, which has `says`. Windows names the
     * buttons in its own language: Enter takes the first, and Escape is Cancel.
     */
    asks: async (setup, says, key, before = async () => {}) => {
      const installer = await desktop.start(setup, dirname(setup), '/P /UPDATE');
      installers.push(installer);
      const box = await until('The question of the installer', async () => {
        for (const { window, visible } of await desktop.windows(installer)) {
          const parts = visible ? await desktop.parts(window) : [];
          // What the progress behind it tells has the question too.
          const isBehind = parts.some(({ name }) => name.startsWith('Nullsoft'));
          if (!isBehind && parts.some(({ name }) => says.test(name))) return window;
        }
      });
      await before();
      await desktop.activate(box);
      await desktop.press(box, key);
      await until('The end of the installer', () => !isRunning(installer));
    },
    /** Another program that reads the app's and lets nobody write it, as a scanner does, until what this answers is called. */
    holds: async () => {
      const reads = `[IO.File]::Open('${executable}', 'Open', 'Read', 'Read')`;
      const held = spawn(
        'powershell.exe',
        ['-NoProfile', '-NonInteractive', '-Command', `$file = ${reads}; 'holds'; Start-Sleep 300`],
        { stdio: ['ignore', 'pipe', 'inherit'], windowsHide: true },
      );
      await once(held.stdout, 'data');
      return async () => {
        held.kill();
        await once(held, 'exit');
      };
    },
    /** What came in the place of the apps `before`: one that starts again is another process. */
    after: (before) => running().filter((id) => !before.includes(id)),
    /** 1.x's page, once `selector` is there. */
    page: async (_, selector) => {
      const page = await nativePage(9541);
      if (await page.evaluate((selector) => !!document.querySelector(selector), selector))
        return page;
      page.close();
    },
    tidy: async () => {
      // One that still asks would go on once the app is gone.
      for (const id of installers.filter(isRunning)) process.kill(id);
      const uninstall = join(folder, 'uninstall.exe');
      if (!existsSync(uninstall)) return;
      execFileSync(uninstall, ['/S']);
      await until('The uninstall', () => installed() === undefined).catch(console.error);
    },
  };
}

/** The app as a Mac has it: a bundle its user drags into a folder, with all it keeps in a home of the check's own. */
function onThisMac() {
  const asked = process.argv.indexOf('--in');
  const folder = asked < 0 ? join(qa, 'Applications') : resolve(process.argv[asked + 1]);
  const bundle = join(folder, `${product}.app`);
  const home = join(qa, 'home');
  /** The QA app's processes, by the path of its own program. */
  const running = () =>
    execFileSync('ps', ['-axo', 'pid=,comm='], { encoding: 'utf8' })
      .split('\n')
      .map((line) => /^\s*(\d+)\s+(.*)$/.exec(line))
      .filter((found) => found?.[2].startsWith(`${bundle}/`))
      .map(([, id]) => Number(id));
  let desktop;
  return {
    bundles: 'app',
    targets: ['darwin-aarch64', 'darwin-aarch64-app', 'darwin-x86_64', 'darwin-x86_64-app'],
    package: (version) => `${binary}_${version}.app.tar.gz`,
    built: () => `macos/${product}.app.tar.gz`,
    data: join(home, 'Library/Application Support', identifier),
    relay: home,
    running,
    desktop: () => {
      rmSync(home, { recursive: true, force: true });
      mkdirSync(home, { recursive: true });
      ownSecrets(home);
      return (desktop = macDesktop(environment(home)));
    },
    installed: () =>
      existsSync(bundle)
        ? execFileSync(
            'plutil',
            [
              ...['-extract', 'CFBundleShortVersionString', 'raw', '-o', '-'],
              join(bundle, 'Contents/Info.plist'),
            ],
            { encoding: 'utf8' },
          ).trim()
        : undefined,
    install: (archive) => {
      mkdirSync(folder, { recursive: true });
      rmSync(bundle, { recursive: true, force: true });
      execFileSync('tar', ['-xzf', archive, '-C', folder]);
    },
    start: () => desktop.open(bundle, home),
    after: async (before) => [await desktop.follow(before.at(-1))],
    page: async (app, selector) => {
      const evaluate = async (script, ...given) => {
        const told = `JSON.stringify((${script})(...${JSON.stringify(given)}) ?? null)`;
        return JSON.parse(await desktop.ask('evaluate', { script: told }, app));
      };
      const page = {
        evaluate,
        click: (selector) =>
          evaluate((selector) => document.querySelector(selector).click(), selector),
        close: () => {},
      };
      return (await evaluate((selector) => !!document.querySelector(selector), selector)) && page;
    },
    tidy: () => {
      rmSync(bundle, { recursive: true, force: true });
      rmSync(home, { recursive: true, force: true });
      // What WebKit and the system keep of an app lies in its user's own home, whatever home the app has.
      for (const own of [
        ...[`WebKit/${identifier}`, `WebKit/${binary}`, `Caches/${identifier}`],
        ...[`Caches/${binary}`, `HTTPStorages/${identifier}`, `Preferences/${identifier}.plist`],
        `Saved Application State/${identifier}.savedState`,
      ])
        rmSync(join(homedir(), 'Library', own), { recursive: true, force: true });
    },
  };
}

const system = onMac ? onThisMac() : onWindows();
const { data } = system;
const setup = (version) => join(packages, system.package(version));
const first = join(earlier, 'packages', system.package('0.2.0'));

function build() {
  const key = join(earlier, 'keys/update-qa.key');
  if (!existsSync(key) || !existsSync(first))
    throw new Error(
      'Run npm run build and scripts/updates-native-smoke.mjs --build 0.2.0 first: they make the 1.x package.',
    );
  mkdirSync(packages, { recursive: true });
  for (const version of versions) {
    if (existsSync(setup(version)) && existsSync(`${setup(version)}.sig`)) continue;
    const folder = pack({
      bundles: system.bundles,
      config: {
        productName: product,
        mainBinaryName: binary,
        identifier,
        version,
        // macOS keeps the library that reads and presses the app (mac-desktop.m) out of a hardened one, as is released.
        ...(onMac && { bundle: { macOS: { hardenedRuntime: false } } }),
        plugins: {
          updater: {
            pubkey: readFileSync(`${key}.pub`, 'utf8').trim(),
            endpoints: [`http://127.0.0.1:${port}${feed}`],
            dangerousInsecureTransportProtocol: true,
          },
        },
      },
      env: {
        TAURI_SIGNING_PRIVATE_KEY: readFileSync(key, 'utf8'),
        TAURI_SIGNING_PRIVATE_KEY_PASSWORD: readFileSync(
          join(earlier, 'keys/password.txt'),
          'utf8',
        ),
        // Updates do not depend on whole-program optimization.
        CARGO_PROFILE_RELEASE_LTO: 'false',
        CARGO_PROFILE_RELEASE_CODEGEN_UNITS: '16',
      },
    });
    const built = join(folder, system.built(version));
    copyFileSync(built, setup(version));
    copyFileSync(`${built}.sig`, `${setup(version)}.sig`);
  }
}

const manifests = {};
function publish(version) {
  const entry = {
    signature: readFileSync(`${setup(version)}.sig`, 'utf8').trim(),
    url: `http://127.0.0.1:${port}/packages/${version}`,
  };
  manifests.stable = {
    version,
    notes: `Update QA ${version}`,
    pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, 'Z'),
    platforms: Object.fromEntries(system.targets.map((target) => [target, entry])),
  };
}

async function main() {
  build();
  if (process.argv.includes('--build')) return;
  const { installed, running, start } = system;
  assert.equal(running().length, 0, 'Close the running Update QA app before this check.');
  assert.equal(installed(), undefined, 'Uninstall the previous Update QA app first.');
  const server = createServer((request, response) => {
    const version = /^\/packages\/([\d.]+)$/.exec(request.url ?? '')?.[1];
    if (request.url === feed && manifests.stable) {
      response.writeHead(200, { 'content-type': 'application/json' });
      response.end(JSON.stringify(manifests.stable));
    } else if (version && versions.includes(version)) {
      const body = readFileSync(setup(version));
      response.writeHead(200, { 'content-length': body.length }).end(body);
    } else response.writeHead(404).end();
  });
  await new Promise((done) => server.listen(port, '127.0.0.1', done));
  mkdirSync(qa, { recursive: true });
  const desktop = system.desktop();
  const relay = await ownRelay(system.relay);
  /** The app that came after `before`, by its window. */
  const next = (what, ...before) =>
    until(what, async () => {
      for (const app of await system.after(before)) {
        const window = windowOf(desktop, app, product);
        if (await until('Its window', window.shown, 20_000)) {
          // Another app may be in front, and then has the keyboard.
          await window.activate();
          return { ...window, app };
        }
      }
    });
  /** The chats, all of which a start of the app moves to History. One that was left at Settings is there again. */
  const lists = async (window, chats) => {
    await window.list('History');
    await window.find('Button', new RegExp(`^${chats[0].title}`));
  };
  const ready = (window) => window.find('Button', 'Restart to update', 90_000);
  try {
    // 1.x, on chats of its own.
    rmSync(data, { recursive: true, force: true });
    const chats = seedChats(data, 12);
    system.install(first);
    await until('The 1.x install', () => installed() === '0.2.0');
    publish('0.3.0');
    const old = await start();
    const page = await until('The 1.x window', () => system.page(old, '.sidebar-tools'));
    pass('installed a 1.x release over seeded chats');

    // The first background check runs 30 seconds after startup.
    await until('1.x’s update to 2.0', () =>
      page.evaluate(() => {
        const button = document.querySelector('.sidebar-tools .update-button');
        return !!button && !button.disabled;
      }),
    );
    await page.click('.sidebar-tools .update-button');
    page.close();
    await until('The 2.0 install', () => installed() === '0.3.0');
    const native = await next('The 2.0 window', old);
    await lists(native, chats);
    await native.picture(join(qa, 'opened.png'));
    pass('1.x downloaded 2.0, restarted into it, and 2.0 opened on the same chats');

    await joinRelay(native, relay);
    publish('0.3.1');
    await native.press(await ready(native));
    await until('The 0.3.1 install', () => installed() === '0.3.1');
    const updated = await next('The updated 2.0 window', old, native.app);
    const answered = relay.answered();
    await lists(updated, chats);
    pass('2.0 updated itself by Restart to update and opened on the chats again');
    await updated.settings('Sync and data');
    await updated.find('Button', 'Disconnect');
    await until('A request of the new version', () => relay.answered() > answered);
    await updated.picture(join(qa, 'on-its-relay.png'));
    pass('the new version is on the relay without being asked for its key');

    // Told not to stay in the tray, an idle window installs the update as it closes.
    publish('0.3.2');
    await ready(updated);
    await updated.picture(join(qa, 'ready.png'));
    await updated.settings('This computer');
    const stays = `Keep running in the ${onMac ? 'menu bar' : 'tray'}`;
    await updated.press(await updated.reach('CheckBox', stays));
    await until('The choice kept', () => {
      const file = join(data, 'tray.json');
      return existsSync(file) && readFileSync(file, 'utf8').includes('false');
    });
    await updated.click('Button', 'Close window');
    await until('The 0.3.2 install', () => installed() === '0.3.2');
    await sleep(3000);
    assert.equal(running().length, 0, 'the app started again after an idle close');
    pass('an idle close installed the next update without starting the app again');

    // The way back: 1.x over 2.0.
    manifests.stable = undefined;
    system.install(first);
    await until('1.x over 2.0', () => installed() === '0.2.0');
    const before = relay.answered();
    const back = await start();
    const again = await until('The 1.x window again', () =>
      system.page(back, '#conversation-tab-history'),
    );
    await until('The chats in 1.x again', async () => {
      // Its page has the tab before it read the chats, and then goes back to the first one.
      await again.click('#conversation-tab-history');
      return again.evaluate((title) => document.body.innerText.includes(title), chats[0].title);
    });
    pass('1.x installed over 2.0 opened on the same chats');
    // Both keep the key under the same name.
    await again.click('.connections-button');
    await until('1.x on the relay', () =>
      again.evaluate(() => !!document.querySelector('.fleet-relay .connection-badge.connected')),
    );
    await until('A request of 1.x', () => relay.answered() > before);
    if (onMac) await windowOf(desktop, back, product).picture(join(qa, 'back-on-its-relay.png'));
    again.close();
    pass('and is on the relay that 2.0 joined');
    if (onMac) return;

    // What an update finds whose user opened the app again before it was installed.
    const [enter, escape] = [0x0d, 0x1b];
    await system.asks(setup('0.3.1'), /is running!/, escape);
    assert(running().includes(back), 'the installer closed the app, whose user had said no');
    assert.equal(installed(), '0.2.0');
    pass(
      'an update that finds the app open again asks, and leaves it as it is where its user says no',
    );
    await system.asks(setup('0.3.1'), /is running!/, enter);
    assert.equal(running().length, 0, 'the app runs on, whose user had said yes');
    assert.equal(installed(), '0.3.1');
    pass('where they say yes it closes the app and is installed');
    const lets = await system.holds();
    await system.asks(setup('0.3.2'), /Please close it first/, enter, lets);
    assert.equal(installed(), '0.3.2');
    pass('a file that another program held is tried again as its user says so');
  } catch (error) {
    for (const app of running()) {
      const windows = await desktop.windows(app).catch(() => []);
      console.log(
        `process ${app}:`,
        windows.map(({ title, visible }) => [title, visible]),
      );
      const seen = windowOf(desktop, app, product).picture(join(qa, `failed-${app}.png`));
      await seen.catch(() => {});
    }
    throw error;
  } finally {
    server.close();
    for (const id of running()) process.kill(id);
    desktop.close();
    relay.close();
    forgetPairing(data, identifier);
    await system.tidy();
    await until('The end of its data', () => {
      rmSync(data, { recursive: true, force: true });
      return true;
    }).catch(console.error);
  }
}
await main();
process.exit();
