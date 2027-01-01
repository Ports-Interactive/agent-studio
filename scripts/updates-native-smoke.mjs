// Native Windows check of signed automatic updates with an isolated QA identity.
//
// Builds three signed NSIS releases of "Agent Studio Update QA" with a throwaway key, serves
// their stable and beta feeds locally as GitHub Releases lays them out, installs the first
// through an unpackaged scheduled task, and drives the installed app over CDP: background
// download, Restart to update, a manifest pairing a newer version with an older signed
// package, a beta reaching only the Beta channel, and installation on an idle close. The QA app
// has its own identifier, product name, executable name, and key, so its installers can never
// close or replace the regular Agent Studio. See docs/standards/releases.md.
//
//   npm run build
//   node scripts/updates-native-smoke.mjs                     The check: its windows open on your screen.
//   node scripts/updates-native-smoke.mjs --build [version …] Only builds those releases, or all: on a
//                                                             Mac too, for native-updates-smoke.mjs.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join, resolve } from 'node:path';
import { nativePage } from './native-page.mjs';
import { verifySignature } from './release.ts';

const onMac = process.platform === 'darwin';
if (process.platform !== 'win32' && !(onMac && process.argv.includes('--build')))
  throw new Error('This check installs a Windows NSIS package.');
const root = resolve(import.meta.dirname, '..');
const qa = join(root, 'artifacts', 'updates-qa');
const product = 'Agent Studio Update QA';
const binary = 'agent-studio-update-qa';
const identifier = 'com.vinicius.agentstudio.update-qa';
const manifestPort = 1471;
// GitHub Releases' layout, where the app finds the beta feed beside the stable one.
const stableFeed = '/releases/latest/download/latest.json';
const betaFeed = '/releases/download/beta-channel/latest.json';
const debugPort = 9541;
const installDir = join(process.env.LOCALAPPDATA ?? '', product);
const executable = join(installDir, `${binary}.exe`);
const packages = join(qa, 'packages');
const target = resolve(process.env.CARGO_TARGET_DIR ?? join(root, 'src-tauri/target'));
const versions = ['0.2.0', '0.2.1', '0.2.2'];
const tauri = join(root, 'node_modules/@tauri-apps/cli/tauri.js');
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const result = { startedAt: new Date().toISOString(), checks: [] };
const pass = (check) => {
  result.checks.push(check);
  console.log(`ok - ${check}`);
};

function powershell(command) {
  return execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', command], {
    encoding: 'utf8',
  }).trim();
}
const qaProcesses = () =>
  powershell(`@(Get-Process -Name '${binary}' -ErrorAction SilentlyContinue).Id -join ','`)
    .split(',')
    .filter(Boolean)
    .map(Number);
const installedVersion = () =>
  powershell(
    `(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*' -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -eq '${product}' }).DisplayVersion`,
  ) || undefined;
async function until(check, message, timeout = 120_000) {
  const deadline = Date.now() + timeout;
  for (;;) {
    try {
      const value = await check();
      if (value) return value;
    } catch {
      // The app may be restarting; keep polling until the deadline.
    }
    assert(Date.now() < deadline, message);
    await sleep(500);
  }
}

// One-shot scheduled task under the interactive user's normal token, outside any packaged
// parent's file virtualization, like scripts/start-windows.ps1.
const runner = join(qa, 'run-unpackaged.ps1');
const runnerScript = String.raw`param([Parameter(Mandatory)][string]$FilePath, [string]$Arguments, [Parameter(Mandatory)][string]$ResultPath, [switch]$Inner)
$ErrorActionPreference = 'Stop'
if ($Inner) {
  try {
    if ($Arguments) { $process = Start-Process -FilePath $FilePath -ArgumentList $Arguments -PassThru -Wait }
    else { $process = Start-Process -FilePath $FilePath -PassThru -Wait }
    @{ status = 'done'; exitCode = $process.ExitCode } | ConvertTo-Json | Set-Content -LiteralPath $ResultPath -Encoding UTF8
    exit 0
  } catch {
    @{ status = 'error'; message = $_.Exception.Message } | ConvertTo-Json | Set-Content -LiteralPath $ResultPath -Encoding UTF8
    exit 1
  }
}
$service = New-Object -ComObject 'Schedule.Service'
$service.Connect()
$folder = $service.GetFolder('\')
$definition = $service.NewTask(0)
$definition.Principal.UserId = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
$definition.Principal.LogonType = 3
$definition.Principal.RunLevel = 0
$definition.Settings.Hidden = $true
$definition.Settings.DisallowStartIfOnBatteries = $false
$definition.Settings.StopIfGoingOnBatteries = $false
$definition.Settings.ExecutionTimeLimit = 'PT5M'
$action = $definition.Actions.Create(0)
$action.Path = Join-Path ([Environment]::GetFolderPath('System')) 'WindowsPowerShell\v1.0\powershell.exe'
$action.Arguments = '-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -File "' + $PSCommandPath + '" -Inner -FilePath "' + $FilePath + '" -ResultPath "' + $ResultPath + '"'
if ($Arguments) { $action.Arguments += ' -Arguments "' + $Arguments + '"' }
$name = 'AgentStudio-UpdateQA-' + [guid]::NewGuid().ToString('N')
$task = $folder.RegisterTaskDefinition($name, $definition, 2, $null, $null, 3)
try {
  $task.Run($null) | Out-Null
  $deadline = (Get-Date).AddMinutes(4)
  do {
    Start-Sleep -Milliseconds 500
    $task = $folder.GetTask($name)
  } while ($task.State -in @(2, 4) -and (Get-Date) -lt $deadline)
  if (!(Test-Path -LiteralPath $ResultPath)) { throw 'The unpackaged command did not report a result.' }
} finally {
  $folder.DeleteTask($name, 0)
}
`;
function unpackaged(file, args) {
  const output = join(qa, `result-${randomBytes(6).toString('hex')}.json`);
  execFileSync('powershell.exe', [
    '-NoProfile',
    '-NonInteractive',
    '-ExecutionPolicy',
    'Bypass',
    '-File',
    runner,
    '-FilePath',
    file,
    ...(args ? ['-Arguments', args] : []),
    '-ResultPath',
    output,
  ]);
  const value = JSON.parse(readFileSync(output, 'utf8').replace(/^\uFEFF/, ''));
  rmSync(output);
  assert.equal(value.status, 'done', value.message);
  return value;
}

// Builds are cached by version and configuration; delete artifacts/updates-qa/packages to
// rebuild them after changing the app.
function build(version, key, password, pubkey) {
  const name = `${binary}_${version}${onMac ? '.app.tar.gz' : '_x64-setup.exe'}`;
  const kept = join(packages, name);
  const base = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8'));
  const settings = JSON.stringify({
    productName: product,
    mainBinaryName: binary,
    version,
    identifier,
    build: { beforeBuildCommand: '' },
    // So that native-updates-smoke.mjs can read and press it (mac-desktop.m).
    ...(onMac && { bundle: { macOS: { hardenedRuntime: false } } }),
    app: {
      windows: [
        {
          ...base.app.windows[0],
          title: product,
          additionalBrowserArgs: `--remote-debugging-port=${debugPort}`,
        },
      ],
    },
    plugins: {
      updater: {
        ...base.plugins.updater,
        pubkey,
        endpoints: [`http://127.0.0.1:${manifestPort}${stableFeed}`],
        dangerousInsecureTransportProtocol: true,
      },
    },
  });
  const used = `${kept}.json`;
  if (
    [kept, `${kept}.sig`, used].every((file) => existsSync(file)) &&
    readFileSync(used, 'utf8') === settings
  )
    return name;
  const config = join(qa, `native-updates-${version}.tauri.json`);
  writeFileSync(config, settings);
  const status = spawnSync(
    process.execPath,
    [tauri, 'build', '--ci', '--config', config, '--bundles', onMac ? 'app' : 'nsis'],
    {
      cwd: root,
      stdio: 'inherit',
      env: {
        ...process.env,
        TAURI_SIGNING_PRIVATE_KEY: key,
        TAURI_SIGNING_PRIVATE_KEY_PASSWORD: password,
        // Update signing and installation do not depend on whole-program optimization.
        CARGO_PROFILE_RELEASE_LTO: 'false',
        CARGO_PROFILE_RELEASE_CODEGEN_UNITS: '16',
        // Sealed by its own hash, as the released one is.
        ...(onMac && { APPLE_SIGNING_IDENTITY: '-' }),
      },
    },
  ).status;
  assert.equal(status, 0, `The ${version} QA build failed.`);
  const built = join(
    target,
    'release/bundle',
    onMac ? `macos/${product}.app.tar.gz` : `nsis/${product}_${version}_x64-setup.exe`,
  );
  mkdirSync(packages, { recursive: true });
  copyFileSync(built, kept);
  copyFileSync(`${built}.sig`, `${kept}.sig`);
  writeFileSync(used, settings);
  return name;
}

function launch() {
  execFileSync('powershell.exe', [
    '-NoProfile',
    '-ExecutionPolicy',
    'Bypass',
    '-File',
    join(root, 'scripts/start-windows.ps1'),
    '-Executable',
    executable,
  ]);
}

async function connect() {
  return until(
    async () => {
      const page = await nativePage(debugPort);
      if (await page.evaluate(() => !!document.querySelector('.sidebar-tools'))) {
        // Closing must quit, and install on an idle close, instead of keeping the tray.
        await page.quitOnClose();
        return page;
      }
      page.close();
    },
    'The QA app did not open its window.',
    60_000,
  );
}
async function screenshot(page, name) {
  const { data } = await page.cdp('Page.captureScreenshot', { format: 'png' });
  writeFileSync(join(qa, name), Buffer.from(data, 'base64'));
}
async function settingsText(page) {
  await page.evaluate(() => {
    if (!document.querySelector('#updates-heading'))
      document.querySelector('button[aria-label="Settings"]').click();
  });
  return until(
    () =>
      page.evaluate(
        () => document.querySelector('#updates-heading')?.closest('section')?.innerText,
      ),
    'Settings did not show App updates.',
    15_000,
  );
}
const updateReady = (page) =>
  page.evaluate(() => {
    const button = document.querySelector('.sidebar-tools .update-button');
    return !!button && !button.disabled && button.innerText.trim() === 'Restart to update';
  });
const updateShown = (page) =>
  page.evaluate(() => !!document.querySelector('.sidebar-tools .update-button'));
const checkForUpdates = (page) =>
  page.evaluate(() =>
    [...document.querySelectorAll('button')]
      .find((button) => button.innerText.trim() === 'Check for updates')
      .click(),
  );
const channels = '[role="radiogroup"][aria-label="Update channel"] [role="radio"]';
async function chooseChannel(page, name) {
  await settingsText(page);
  await page.evaluate(
    (selector, name) =>
      [...document.querySelectorAll(selector)]
        .find((radio) => radio.innerText.trim() === name)
        .click(),
    channels,
    name,
  );
}
const chosenChannel = (page) =>
  page.evaluate(
    (selector) =>
      [...document.querySelectorAll(selector)]
        .find((radio) => radio.getAttribute('aria-checked') === 'true')
        ?.innerText.trim(),
    channels,
  );
const settingsSay = (page, pattern, message) =>
  until(async () => pattern.test(await settingsText(page)), message, 60_000);

/** The releases to build alone, or none for the whole check. */
const only = process.argv.includes('--build')
  ? process.argv.slice(process.argv.indexOf('--build') + 1)
  : undefined;
if (!only) {
  assert.equal(qaProcesses().length, 0, 'Close the running Update QA app before this check.');
  assert.equal(installedVersion(), undefined, 'Uninstall the previous Update QA app first.');
}
mkdirSync(qa, { recursive: true });
writeFileSync(runner, runnerScript);
const keyDir = join(qa, 'keys');
const key = join(keyDir, 'update-qa.key');
const passwordFile = join(keyDir, 'password.txt');
if (!existsSync(key)) {
  mkdirSync(keyDir, { recursive: true });
  writeFileSync(passwordFile, randomBytes(18).toString('base64url'));
  execFileSync(
    process.execPath,
    [tauri, 'signer', 'generate', '--ci', '-w', key, '-p', readFileSync(passwordFile, 'utf8')],
    { stdio: 'ignore' },
  );
}
const pubkey = readFileSync(`${key}.pub`, 'utf8').trim();
const password = readFileSync(passwordFile, 'utf8');
const names = Object.fromEntries(
  (only?.length ? only : versions).map((version) => [
    version,
    build(version, key, password, pubkey),
  ]),
);
for (const [version, name] of Object.entries(names)) {
  const signed = verifySignature(
    readFileSync(join(packages, name)),
    readFileSync(join(packages, `${name}.sig`), 'utf8'),
    pubkey,
  );
  assert.equal(signed.version, version);
}
pass('bundler signatures carry their version and pass the release verifier');
if (only) process.exit(0);

const manifests = {};
const server = createServer((request, response) => {
  const file = /^\/packages\/([\w.-]+)$/.exec(request.url ?? '')?.[1];
  const manifest =
    request.url === stableFeed
      ? manifests.stable
      : request.url === betaFeed
        ? manifests.beta
        : undefined;
  if (manifest) {
    response.writeHead(200, { 'content-type': 'application/json' });
    response.end(JSON.stringify(manifest));
  } else if (file && existsSync(join(packages, file))) {
    const data = readFileSync(join(packages, file));
    response.writeHead(200, {
      'content-type': 'application/octet-stream',
      'content-length': data.length,
    });
    response.end(data);
  } else response.writeHead(404).end();
});
await new Promise((done) => server.listen(manifestPort, '127.0.0.1', done));
// As the release workflow does, every release goes to the beta feed and a stable one to the
// stable feed too. `version` may differ from `announced` to simulate a tampered manifest.
function publish(announced, { version = announced, beta = false } = {}) {
  const name = names[version];
  const entry = {
    signature: readFileSync(join(packages, `${name}.sig`), 'utf8').trim(),
    url: `http://127.0.0.1:${manifestPort}/packages/${name}`,
  };
  manifests.beta = {
    version: announced,
    notes: `Update QA ${announced}`,
    pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, 'Z'),
    platforms: { 'windows-x86_64': entry, 'windows-x86_64-nsis': entry },
  };
  if (!beta) manifests.stable = manifests.beta;
}

let page;
try {
  unpackaged(join(packages, names['0.2.0']), '/S /NS');
  await until(() => installedVersion() === '0.2.0', 'The 0.2.0 QA install did not finish.');
  pass('installed 0.2.0 through an unpackaged task');

  publish('0.2.1');
  launch();
  page = await connect();
  const first = qaProcesses();
  assert.equal(first.length, 1);
  // The first background check runs 30 seconds after startup.
  await until(() => updateReady(page), 'The 0.2.1 update was not downloaded.');
  const ready = await settingsText(page);
  assert.match(ready, /Current version 0\.2\.0/);
  assert.match(ready, /Version 0\.2\.1 is ready/);
  await screenshot(page, 'ready.png');
  pass('downloaded and verified 0.2.1 in the background, then offered Restart to update');

  await page.click('.sidebar-tools .update-button');
  page.close();
  await until(() => !qaProcesses().includes(first[0]), 'The 0.2.0 app did not exit.', 30_000);
  await until(() => installedVersion() === '0.2.1', 'The 0.2.1 update was not installed.');
  const relaunched = await until(
    () => qaProcesses().find((id) => id !== first[0]),
    'The updated app did not relaunch.',
    60_000,
  );
  page = await connect();
  assert.match(await settingsText(page), /Current version 0\.2\.1/);
  pass(`Restart to update installed 0.2.1 and relaunched it (process ${relaunched})`);

  // A manifest cannot pair a newer version number with an older signed package.
  publish('0.2.9', { version: '0.2.2' });
  await checkForUpdates(page);
  const tampered = await until(
    () =>
      page.evaluate(
        () =>
          document
            .querySelector('#updates-heading')
            ?.closest('section')
            ?.querySelector('[role="alert"]')?.innerText,
      ),
    'The tampered manifest was not rejected.',
    60_000,
  );
  assert.match(tampered, /failed signature verification/);
  assert.equal(
    await page.evaluate(() => document.querySelector('.sidebar-tools .update-button')),
    null,
  );
  await screenshot(page, 'tampered.png');
  pass('rejected a manifest announcing 0.2.9 with the 0.2.2 package signature');

  // A beta reaches only copies that follow Beta, which download it as soon as it is chosen.
  publish('0.2.1');
  publish('0.2.2', { beta: true });
  await checkForUpdates(page);
  await settingsSay(page, /Up to date\./, 'Stable did not stay on 0.2.1.');
  assert.equal(await chosenChannel(page), 'Stable');
  assert.equal(await updateShown(page), false);
  await chooseChannel(page, 'Beta');
  await until(() => updateReady(page), 'Choosing Beta did not download 0.2.2.', 60_000);
  assert.match(await settingsText(page), /Version 0\.2\.2 is ready/);
  await screenshot(page, 'beta.png');
  pass('Stable ignored the 0.2.2 beta, and choosing Beta downloaded it at once');

  // Going back to Stable drops the beta it downloaded, so Restart to update cannot install it.
  await chooseChannel(page, 'Stable');
  await settingsSay(page, /Up to date\./, 'Choosing Stable again did not check Stable.');
  assert.equal(await updateShown(page), false);
  pass('choosing Stable again dropped the downloaded beta');

  await chooseChannel(page, 'Beta');
  await until(() => updateReady(page), 'Choosing Beta again did not download 0.2.2.', 60_000);
  await page.click('button[aria-label="Close window"]');
  page.close();
  page = undefined;
  await until(() => !qaProcesses().length, 'The QA app did not close.', 30_000);
  await until(() => installedVersion() === '0.2.2', 'Closing did not install 0.2.2.');
  // Installing while closing must not reopen the app.
  await sleep(8000);
  assert.deepEqual(qaProcesses(), []);
  pass('closing an idle app installed the 0.2.2 beta without relaunching it');

  // The choice outlives the update, and a copy that leaves Beta keeps its newer version.
  launch();
  page = await connect();
  assert.match(await settingsText(page), /Current version 0\.2\.2/);
  assert.equal(await chosenChannel(page), 'Beta');
  await chooseChannel(page, 'Stable');
  await settingsSay(
    page,
    /Stays on 0\.2\.2 until a newer stable release\./,
    'Leaving Beta did not keep 0.2.2.',
  );
  assert.equal(await updateShown(page), false);
  await screenshot(page, 'ahead.png');
  pass('Beta lasted through the update, and leaving it kept 0.2.2 until a newer stable release');
  await page.click('button[aria-label="Close window"]');
  page.close();
  page = undefined;
  await until(() => !qaProcesses().length, 'The QA app did not close.', 30_000);
  result.passed = true;
} finally {
  page?.close();
  server.close();
  for (const id of qaProcesses()) powershell(`Stop-Process -Id ${id} -Force`);
  if (existsSync(join(installDir, 'uninstall.exe'))) {
    unpackaged(join(installDir, 'uninstall.exe'), '/S');
    await until(() => !installedVersion(), 'The QA app was not uninstalled.', 60_000);
  }
  // Remove only this QA identity's own data.
  for (const base of [process.env.LOCALAPPDATA, process.env.APPDATA]) {
    const data = join(base, identifier);
    assert(data.endsWith('update-qa'));
    rmSync(data, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
  }
  result.finishedAt = new Date().toISOString();
  writeFileSync(join(qa, 'result.json'), `${JSON.stringify(result, null, 2)}\n`);
}
