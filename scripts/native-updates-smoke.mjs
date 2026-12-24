// Native check that 1.x updates itself to 2.0 and 2.0 to what follows it (docs/MIGRATION-2.0.md,
// ticket 2), with an isolated QA identity. It installs a 1.x release of "Agent Studio Update QA"
// that scripts/updates-native-smoke.mjs built, gives it chats, and publishes signed builds of the
// native app to its feed: 1.x downloads 2.0 and restarts into it, the native window opens on the
// same chats, updates itself by Restart to update, and installs the next one as it closes idle. Then
// the 1.x release is installed over it, as one who goes back does, and opens on the chats again.
// The native window is read and pressed as a screen reader does, through UI Automation.
//
// The QA app has its own identifier, product name, executable name and key, so its installers can
// never close or replace the regular Agent Studio.
//
//   npm run build && node scripts/updates-native-smoke.mjs --build 0.2.0
//                                             Once, for the 1.x package and the QA key.
//   node scripts/native-updates-smoke.mjs     [--build] only builds the native packages. Without it
//                                             the check's windows open on your screen.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { pack } from './native-package.mjs';
import { nativePage } from './native-page.mjs';
import { seedChats } from './native-app.mjs';

if (process.platform !== 'win32') throw new Error('This check installs a Windows NSIS package.');
const root = resolve(import.meta.dirname, '..');
const earlier = join(root, 'artifacts/updates-qa');
const qa = join(root, 'artifacts/native-updates-qa');
const packages = join(qa, 'packages');
const product = 'Agent Studio Update QA';
const binary = 'agent-studio-update-qa';
const identifier = 'com.vinicius.agentstudio.update-qa';
const data = join(process.env.LOCALAPPDATA, identifier);
const executable = join(process.env.LOCALAPPDATA, product, `${binary}.exe`);
const port = 1471;
const feed = '/releases/latest/download/latest.json';
const versions = ['0.3.0', '0.3.1', '0.3.2'];
const first = join(earlier, 'packages', `${binary}_0.2.0_x64-setup.exe`);
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const pass = (check) => console.log(`ok - ${check}`);
const setup = (version) => join(packages, `${binary}_${version}_x64-setup.exe`);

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
      bundles: 'nsis',
      config: {
        productName: product,
        mainBinaryName: binary,
        identifier,
        version,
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
    const built = join(folder, 'nsis', `${product}_${version}_x64-setup.exe`);
    copyFileSync(built, setup(version));
    copyFileSync(`${built}.sig`, `${setup(version)}.sig`);
  }
}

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
const installed = () =>
  powershell(
    `(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*' -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -eq '${product}' }).DisplayVersion`,
  ) || undefined;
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

/** The native window as assistive technology has it. */
function reader() {
  const helper = spawn(
    'powershell.exe',
    [
      '-NoProfile',
      '-NonInteractive',
      '-ExecutionPolicy',
      'Bypass',
      '-File',
      join(root, 'scripts/ui-automation.ps1'),
    ],
    { stdio: ['pipe', 'pipe', 'inherit'], windowsHide: true },
  );
  const answers = createInterface({ input: helper.stdout })[Symbol.asyncIterator]();
  const ask = async (action, request = {}) => {
    helper.stdin.write(`${JSON.stringify({ action, ...request })}\n`);
    const { value, done } = await answers.next();
    if (done) throw new Error('The reader ended.');
    const { result, error } = JSON.parse(value);
    if (error) throw new Error(`${action}: ${error}`);
    return result;
  };
  return {
    /** The names of the elements in a process's window, of one kind when given. */
    names: (process, kind) => ask('names', { process, kind }),
    /** Presses a control once it is there. */
    press: async (process, name) => {
      const there = async () => (await ask('names', { process })).includes(name);
      await until(name, there);
      await ask('press', { process, name });
    },
    picture: (process, path) => ask('picture', { process, path }),
    close: () => helper.stdin.end(),
  };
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
    platforms: { 'windows-x86_64': entry, 'windows-x86_64-nsis': entry },
  };
}

async function main() {
  build();
  if (process.argv.includes('--build')) return;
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
  const window = reader();
  mkdirSync(qa, { recursive: true });
  try {
    // 1.x, on chats of its own.
    rmSync(data, { recursive: true, force: true });
    const chats = seedChats(data, 12);
    execFileSync(first, ['/S', '/NS']);
    await until('The 1.x install', () => installed() === '0.2.0');
    publish('0.3.0');
    spawn(executable, { detached: true, stdio: 'ignore' }).unref();
    const page = await until('The 1.x window', async () => {
      const page = await nativePage(9541);
      if (await page.evaluate(() => !!document.querySelector('.sidebar-tools'))) return page;
      page.close();
    });
    const [before] = running();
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
    const native = await until('The 2.0 window', () => running().find((id) => id !== before));
    // A start of the app moves every chat to History.
    const history = `History ${chats.length}`;
    const lists = async (process) => {
      await window.press(process, history);
      await until('The chats in 2.0', async () =>
        (await window.names(process)).includes(chats[0].title),
      );
    };
    await lists(native);
    await window.picture(native, join(qa, 'opened.png'));
    pass('1.x downloaded 2.0, restarted into it, and 2.0 opened on the same chats');

    publish('0.3.1');
    await until('2.0’s own update', async () =>
      (await window.names(native, 'button')).includes('Restart to update'),
    );
    await window.picture(native, join(qa, 'ready.png'));
    await window.press(native, 'Restart to update');
    await until('The 0.3.1 install', () => installed() === '0.3.1');
    const next = await until('The updated 2.0 window', () => running().find((id) => id !== native));
    await lists(next);
    pass('2.0 updated itself by Restart to update and opened on the chats again');

    // Told not to stay in the tray, an idle window installs the update as it closes.
    publish('0.3.2');
    await until('The next update', async () =>
      (await window.names(next, 'button')).includes('Restart to update'),
    );
    await window.press(next, 'Settings');
    await window.press(next, 'Keep running in the system tray when the window closes');
    await until('The choice kept', () => {
      const file = join(data, 'tray.json');
      return existsSync(file) && readFileSync(file, 'utf8').includes('false');
    });
    powershell(`(Get-Process -Id ${next}).CloseMainWindow() | Out-Null`);
    await until('The 0.3.2 install', () => installed() === '0.3.2');
    await sleep(3000);
    assert.equal(running().length, 0, 'the app started again after an idle close');
    pass('an idle close installed the next update without starting the app again');

    // The way back: 1.x's installer over 2.0.
    manifests.stable = undefined;
    execFileSync(first, ['/S', '/NS']);
    await until('1.x over 2.0', () => installed() === '0.2.0');
    spawn(executable, { detached: true, stdio: 'ignore' }).unref();
    const again = await until('The 1.x window again', async () => {
      const page = await nativePage(9541);
      if (await page.evaluate(() => !!document.querySelector('#conversation-tab-history')))
        return page;
      page.close();
    });
    await again.click('#conversation-tab-history');
    await until('The chats in 1.x again', () =>
      again.evaluate((title) => document.body.innerText.includes(title), chats[0].title),
    );
    again.close();
    pass('1.x installed over 2.0 opened on the same chats');
  } finally {
    window.close();
    server.close();
    for (const id of running()) process.kill(id);
    const uninstall = join(process.env.LOCALAPPDATA, product, 'uninstall.exe');
    if (existsSync(uninstall)) {
      execFileSync(uninstall, ['/S']);
      await until('The uninstall', () => installed() === undefined).catch(console.error);
    }
    rmSync(data, { recursive: true, force: true });
  }
}
await main();
process.exit();
