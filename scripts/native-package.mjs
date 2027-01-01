// Builds the installers of the native app (native/, docs/decisions/native-window.md) with Tauri's
// own bundler, as 1.x's are built: the same NSIS and MSI installers, macOS app and update
// signatures, under the same names and identity, so that each replaces the other in place.
//
//   node scripts/native-package.mjs [--bundles nsis] [--config <file or JSON>] [--no-sign]
//                                   [--target universal-apple-darwin [--programs <folder>]]
//   node scripts/native-package.mjs --program --target aarch64-apple-darwin
//
// `--target` builds for another processor than this computer's, or a Mac's app for both kinds of
// Mac at once, as it is released. `--program` builds the program alone, and `--programs` takes both
// from computers that did, each in the folder `program-<its target>`. `--config` changes
// native/tauri.conf.json for a build of its own, as a QA build's name, identifier, version and feed.
// Signing reads TAURI_SIGNING_PRIVATE_KEY, as `tauri build` does.
import { execFileSync } from 'node:child_process';
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { startsOn } from './native-macos-imports.mjs';

const root = resolve(import.meta.dirname, '..');
const native = join(root, 'native');
const tauri = join(root, 'node_modules/@tauri-apps/cli/tauri.js');
const suffix = process.platform === 'win32' ? '.exe' : '';
/** What Tauri calls an app for both kinds of Mac, and what each kind is built for. */
const BOTH_MACS = 'universal-apple-darwin';
const MACS = ['aarch64-apple-darwin', 'x86_64-apple-darwin'];

/** Changes `value` as a JSON merge patch does, as build.rs and Tauri merge a configuration. */
export function merged(value, change) {
  if (change === null || typeof change !== 'object' || Array.isArray(change)) return change;
  const result = { ...(value && typeof value === 'object' && !Array.isArray(value) ? value : {}) };
  for (const [name, part] of Object.entries(change))
    if (part === null) delete result[name];
    else result[name] = merged(result[name], part);
  return result;
}

/** What a build is made with: its whole configuration, its folder and the environment of its tools. */
function made(config, env) {
  const base = JSON.parse(readFileSync(join(native, 'tauri.conf.json'), 'utf8'));
  const whole = merged(base, config);
  const builds = resolve(process.env.CARGO_TARGET_DIR ?? join(native, 'target'));
  const building = { ...process.env, ...env, CARGO_TARGET_DIR: builds };
  if (process.platform === 'darwin') {
    // Without an identity of Apple's a Mac's app is sealed by its own hash, as 1.x's is: what the linker signs is the
    // program alone, and macOS calls such an app damaged once it was downloaded.
    building.APPLE_SIGNING_IDENTITY ??= '-';
    // The oldest macOS it is to start on, as `tauri build` tells the compilers, whatever this computer has set.
    building.MACOSX_DEPLOYMENT_TARGET = whole.bundle.macOS.minimumSystemVersion;
  }
  return { whole, builds, building };
}

/** Where a build for `target`, or for this computer, lies in the folder `builds`. */
const programOf = (builds, target = '') => join(builds, target, 'release', `agent-studio${suffix}`);

/** Builds the program for each of these targets, or for this computer, and answers where they lie. */
export function compile({ config = {}, targets = [], env = {} } = {}) {
  const { whole, builds, building } = made(config, env);
  // What the web views show, which the binary holds.
  execFileSync(process.execPath, [join(root, 'scripts/native-web.mjs')], { stdio: 'inherit' });
  const asked = targets.flatMap((target) => ['--target', target]);
  execFileSync('cargo', ['build', '--release', '--locked', '--bin', 'agent-studio', ...asked], {
    cwd: native,
    stdio: 'inherit',
    env: { ...building, TAURI_CONFIG: JSON.stringify(config) },
  });
  const programs = targets.length
    ? targets.map((target) => programOf(builds, target))
    : [programOf(builds)];
  if (process.platform === 'darwin')
    for (const program of programs) startsOn(program, whole.bundle.macOS.minimumSystemVersion);
  return programs;
}

/** Builds the release and its installers, and answers the folder that holds them. */
export function pack({ config = {}, bundles, target, programs, sign = true, env = {} } = {}) {
  const { whole, builds, building } = made(config, env);
  const program = programOf(builds, target);
  const release = dirname(program);
  if (target === BOTH_MACS) {
    const each = programs
      ? MACS.map((own) => join(resolve(programs), `program-${own}`, 'agent-studio'))
      : compile({ config, targets: MACS, env });
    mkdirSync(release, { recursive: true });
    execFileSync('lipo', ['-create', '-output', program, ...each], { stdio: 'inherit' });
    chmodSync(program, 0o755);
  } else compile({ config, targets: target ? [target] : [], env });
  // The bundler looks for the program under the name it installs.
  if (whole.mainBinaryName)
    copyFileSync(program, join(release, `${whole.mainBinaryName}${suffix}`));
  execFileSync(
    process.execPath,
    [
      ...[tauri, 'bundle', '--ci', '--config', JSON.stringify(config)],
      ...(target ? ['--target', target] : []),
      ...(bundles ? ['--bundles', bundles] : []),
      ...(sign ? [] : ['--no-sign']),
    ],
    { cwd: native, stdio: 'inherit', env: building },
  );
  const folder = join(release, 'bundle');
  if (!existsSync(folder)) throw new Error('The bundler left no installers.');
  return folder;
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  const args = process.argv.slice(2);
  const option = (name) => {
    const at = args.indexOf(name);
    return at < 0 ? undefined : args[at + 1];
  };
  const read = (text) => JSON.parse(existsSync(text) ? readFileSync(text, 'utf8') : text);
  const config = option('--config') ? read(option('--config')) : {};
  const target = option('--target');
  if (args.includes('--program'))
    console.log(...compile({ config, targets: target ? [target] : [] }));
  else
    console.log(
      pack({
        config,
        target,
        bundles: option('--bundles'),
        programs: option('--programs'),
        sign: !args.includes('--no-sign'),
      }),
    );
}
