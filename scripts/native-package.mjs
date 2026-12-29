// Builds the installers of the native app (native/, docs/decisions/native-window.md) with Tauri's
// own bundler, as 1.x's are built: the same NSIS and MSI installers, macOS app and update
// signatures, under the same names and identity, so that each replaces the other in place.
//
//   node scripts/native-package.mjs [--bundles nsis] [--config <file or JSON>] [--no-sign]
//
// `--config` changes native/tauri.conf.json for a build of its own, as a QA build's name,
// identifier, version and feed. Signing reads TAURI_SIGNING_PRIVATE_KEY, as `tauri build` does.
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const native = join(root, 'native');
const tauri = join(root, 'node_modules/@tauri-apps/cli/tauri.js');
const suffix = process.platform === 'win32' ? '.exe' : '';

/** Changes `value` as a JSON merge patch does, as build.rs and Tauri merge a configuration. */
export function merged(value, change) {
  if (change === null || typeof change !== 'object' || Array.isArray(change)) return change;
  const result = { ...(value && typeof value === 'object' && !Array.isArray(value) ? value : {}) };
  for (const [name, part] of Object.entries(change))
    if (part === null) delete result[name];
    else result[name] = merged(result[name], part);
  return result;
}

/** Builds the release and its installers, and answers the folder that holds them. */
export function pack({ config = {}, bundles, sign = true, env = {} } = {}) {
  const base = JSON.parse(readFileSync(join(native, 'tauri.conf.json'), 'utf8'));
  const whole = merged(base, config);
  const change = JSON.stringify(config);
  const target = resolve(process.env.CARGO_TARGET_DIR ?? join(native, 'target'));
  // Without an identity of Apple's a Mac's app is sealed by its own hash, as 1.x's is: what the linker signs is the
  // program alone, and macOS calls such an app damaged once it was downloaded.
  const seals = process.platform === 'darwin' && { APPLE_SIGNING_IDENTITY: '-' };
  const building = { ...seals, ...process.env, ...env, CARGO_TARGET_DIR: target };
  // What the web views show, which the binary holds.
  execFileSync(process.execPath, [join(root, 'scripts/native-web.mjs')], { stdio: 'inherit' });
  execFileSync('cargo', ['build', '--release', '--locked', '--bin', 'agent-studio'], {
    cwd: native,
    stdio: 'inherit',
    env: { ...building, TAURI_CONFIG: change },
  });
  // The bundler looks for the program under the name it installs.
  const program = join(target, 'release', `agent-studio${suffix}`);
  if (whole.mainBinaryName)
    copyFileSync(program, join(target, 'release', `${whole.mainBinaryName}${suffix}`));
  execFileSync(
    process.execPath,
    [
      ...[tauri, 'bundle', '--ci', '--config', change],
      ...(bundles ? ['--bundles', bundles] : []),
      ...(sign ? [] : ['--no-sign']),
    ],
    { cwd: native, stdio: 'inherit', env: building },
  );
  const folder = join(target, 'release/bundle');
  if (!existsSync(folder)) throw new Error('The bundler left no installers.');
  return folder;
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  const args = process.argv.slice(2);
  const option = (name) => {
    const at = args.indexOf(name);
    return at < 0 ? undefined : args[at + 1];
  };
  const config = option('--config');
  const read = (text) => JSON.parse(existsSync(text) ? readFileSync(text, 'utf8') : text);
  console.log(
    pack({
      config: config ? read(config) : {},
      bundles: option('--bundles'),
      sign: !args.includes('--no-sign'),
    }),
  );
}
