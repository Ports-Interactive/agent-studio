// Offline preview packaging. No release command, installed profile, publisher,
// environment-supplied installer or signing key is used in this program.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import {
  chmod,
  copyFile,
  lstat,
  mkdir,
  mkdtemp,
  readFile,
  readdir,
  realpath,
  writeFile,
} from 'node:fs/promises';
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const desktop = dirname(here);
const windows = process.platform === 'win32';
const executable = windows ? 'studio-gpui.exe' : 'studio-gpui';

function assertChild(root, path) {
  const rel = relative(root, path);
  assert(
    rel && !isAbsolute(rel) && rel !== '..' && !rel.startsWith('..' + sep),
    'Expected a build inside this checkout',
  );
}

async function fingerprint(path, requireProbe = false) {
  const hash = createHash('sha256');
  const marker = Buffer.from('--check-startup');
  let last = Buffer.alloc(0);
  let startup = false;
  for await (const data of createReadStream(path)) {
    hash.update(data);
    if (requireProbe && !startup) {
      const bytes = Buffer.concat([last, data]);
      startup = bytes.includes(marker);
      last = bytes.subarray(Math.max(0, bytes.length - marker.length));
    }
  }
  if (requireProbe) assert(startup, 'Build must support standalone --check-startup');
  return hash.digest('hex');
}

function privateEnvironment(root, profile) {
  const env = {};
  for (const key of [
    'SystemRoot',
    'WINDIR',
    'COMSPEC',
    'OS',
    'PATHEXT',
    'PROCESSOR_ARCHITECTURE',
  ]) {
    if (process.env[key]) env[key] = process.env[key];
  }
  return {
    ...env,
    PATH: windows ? join(env.SystemRoot, 'System32') : '/usr/bin:/bin',
    HOME: root,
    USERPROFILE: root,
    LOCALAPPDATA: root,
    APPDATA: root,
    TEMP: root,
    TMP: root,
    TMPDIR: root,
    STUDIO_GPUI_PROFILE: profile,
    DISABLE_AUTOUPDATER: '1',
    DISABLE_TELEMETRY: '1',
  };
}

function run(file, args, cwd, env, status = 0) {
  const result = spawnSync(file, args, { cwd, env, windowsHide: true, stdio: 'ignore' });
  if (result.error) throw result.error;
  assert.equal(result.status, status, basename(file) + ' exited unexpectedly');
}

async function checkStartup(file, sandbox) {
  const path = join(sandbox, 'test profile');
  const check = (profile, expected) =>
    run(file, ['--check-startup'], sandbox, privateEnvironment(sandbox, profile), expected);
  check(path, 0);
  assert.deepEqual(await readdir(path), []);
  const existing = join(path, 'installation.json');
  await writeFile(existing, 'synthetic', { flag: 'wx' });
  check(path, 0);
  check(existing, 1);
  check('relative', 1);
  assert.equal(await readFile(existing, 'utf8'), 'synthetic');
  assert.deepEqual(await readdir(path), ['installation.json']);
}

/** The only test executable accepted is the host's isolated integration harness.
 * Its archive is labelled as a fixture and cannot be mistaken for the desktop. */
export async function packagePreview(input, fixture = false) {
  const original = await realpath(input);
  const root = await realpath(desktop);
  assertChild(root, original);
  assert((await lstat(original)).isFile(), 'Expected a regular executable');
  if (fixture) {
    assertChild(await realpath(join(desktop, 'host', 'target')), original);
    assert.match(basename(original), /^journeys-[0-9a-f]+(?:\.exe)?$/);
  } else {
    assertChild(await realpath(join(desktop, 'target')), original);
    assert.equal(basename(original), executable);
  }
  const source = await fingerprint(original, true);
  const output = join(here, 'target', 'packages');
  await mkdir(output, { recursive: true });
  const destination = await realpath(output);
  assertChild(await realpath(here), destination);
  const dir = await mkdtemp(join(destination, fixture ? 'probe-' : 'desktop-'));
  const staged = join(dir, 'stage');
  const unpacked = join(dir, 'unpacked');
  const sandbox = join(dir, 'sandbox');
  await Promise.all([staged, unpacked, sandbox].map((path) => mkdir(path)));
  const name = fixture ? basename(original) : executable;
  const bundle = fixture ? 'startup-fixture' : 'Agent-Studio-GPUI-preview';
  const version = (await readFile(join(desktop, 'Cargo.toml'), 'utf8')).match(
    /^version\s*=\s*"([^"]+)"\s*$/m,
  )?.[1];
  assert(version, 'Missing desktop version');
  const files = { [name]: source };
  await copyFile(original, join(staged, name));
  if (!windows) await chmod(join(staged, name), 0o755);
  if (!fixture) {
    // The portable launcher never requests an installed terminal login. Opening
    // the executable directly still uses the normal separate GPUI profile.
    const launcher = windows ? 'Launch.cmd' : 'Launch.sh';
    const script = windows
      ? '@echo off\r\nsetlocal\r\nset "STUDIO_GPUI_PROFILE=%~dp0profile"\r\n"%~dp0studio-gpui.exe"\r\n'
      : '#!/bin/sh\nset -eu\nhere=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)\nexport STUDIO_GPUI_PROFILE="$here/profile"\nexec "$here/studio-gpui"\n';
    const path = join(staged, launcher);
    await writeFile(path, script, { mode: 0o755, flag: 'wx' });
    files[launcher] = await fingerprint(path);
  }
  const info = {
    kind: fixture ? 'host-startup-test' : 'gpui-portable-preview',
    version,
    platform: process.platform,
    arch: process.arch,
    files,
  };
  const manifest = 'bundle.json';
  await writeFile(join(staged, manifest), JSON.stringify(info, null, 2) + '\n', { flag: 'wx' });
  const archive = join(dir, bundle + (windows ? '.zip' : '.tar.gz'));
  const env = privateEnvironment(sandbox, join(sandbox, 'test profile'));
  const tar = windows ? join(env.SystemRoot, 'System32', 'tar.exe') : '/usr/bin/tar';
  const entries = [...Object.keys(files), manifest];
  run(tar, [windows ? '-acf' : '-czf', archive, ...entries], staged, env);
  run(tar, ['-xf', archive], unpacked, env);
  assert.deepEqual((await readdir(unpacked)).sort(), entries.sort());
  assert.deepEqual(JSON.parse(await readFile(join(unpacked, manifest), 'utf8')), info);
  for (const [file, digest] of Object.entries(files)) {
    const path = join(unpacked, file);
    assert((await lstat(path)).isFile());
    assert.equal(await fingerprint(path), digest);
  }
  await checkStartup(join(unpacked, name), sandbox);
  const hash = await fingerprint(archive);
  await writeFile(archive + '.sha256', hash + '  ' + basename(archive) + '\n', { flag: 'wx' });
  return { ...info, archive, sha256: hash };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  assert(process.argv.length <= 3, 'Expected only a local studio-gpui build path');
  console.log(
    JSON.stringify(
      await packagePreview(process.argv[2] ?? join(desktop, 'target', 'release', executable)),
      null,
      2,
    ),
  );
}
