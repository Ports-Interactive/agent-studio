// Type-checks the native app (native/) for macOS from another system, so that what only a Mac
// builds does not break unseen. Nothing is linked or run: what the crates write in C is compiled
// against stand-in headers, and what is Objective-C is left out.
//
//   node scripts/native-macos-check.mjs [check | clippy] [arguments …]
//
// With `--all-targets --features pictures,checks` its tests, pictures and checks are looked at too.
// It needs a clang, on PATH or named by CC_aarch64_apple_darwin, and Rust's macOS target:
//   rustup target add aarch64-apple-darwin --toolchain <that of native/rust-toolchain.toml>
import { execFileSync, spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const native = join(root, 'native');
const work = join(root, 'artifacts/native-macos-check');
const target = 'aarch64-apple-darwin';
const variable = target.replaceAll('-', '_');
const clang = process.env[`CC_${variable}`] ?? 'clang';
const tool = (name) => clang.replace(/clang(\.exe)?$/, (_, suffix = '') => name + suffix);

/** Rewrites a copied file, whose line endings may be Windows'. */
function rewrite(file, change) {
  const text = readFileSync(file, 'utf8').replaceAll('\r\n', '\n');
  const changed = change(text);
  if (changed === text) throw new Error(`${file} is not as this check knows it.`);
  writeFileSync(file, changed);
}

/** Apple's part of the GPUI fork, whose build script runs here as it does on a Mac. */
function apple() {
  const crate = join(work, 'gpui_platform_apple');
  cpSync(join(native, 'vendor/gpui_platform_apple'), crate, { recursive: true });
  const onMac = '#[cfg(any(target_os = "macos", target_os = "ios"))]';
  rewrite(join(crate, 'build.rs'), (text) =>
    text
      .replaceAll(onMac, '#[cfg(all())]')
      // Shaders are compiled as the app starts, where no Metal compiler is at hand.
      .replaceAll('#[cfg(feature = "runtime_shaders")]', '#[cfg(all())]')
      .replaceAll('#[cfg(not(feature = "runtime_shaders"))]', '#[cfg(any())]'),
  );
  rewrite(join(crate, 'Cargo.toml'), (text) =>
    text.replaceAll(
      `[target.'cfg(any(target_os = "macos", target_os = "ios"))'.build-dependencies`,
      '[build-dependencies',
    ),
  );
  for (const name of readdirSync(join(crate, 'src'), { recursive: true })) {
    const file = join(crate, 'src', name);
    if (!file.endsWith('.rs')) continue;
    const text = readFileSync(file, 'utf8');
    writeFileSync(file, text.replaceAll('feature = "runtime_shaders"', 'all()'));
  }
  return crate;
}

/** The notifications' crate without the Objective-C its build script compiles. */
function notifications() {
  const lock = readFileSync(join(native, 'Cargo.lock'), 'utf8');
  const version = /name = "mac-notification-sys"\r?\nversion = "([^"]+)"/.exec(lock)?.[1];
  const sources = join(process.env.CARGO_HOME ?? join(homedir(), '.cargo'), 'registry/src');
  const name = `mac-notification-sys-${version}`;
  const from = readdirSync(sources).find((index) =>
    readdirSync(join(sources, index)).includes(name),
  );
  if (!from) throw new Error(`Run cargo fetch in native first: ${name} is not here.`);
  const crate = join(work, 'mac-notification-sys');
  cpSync(join(sources, from, name), crate, { recursive: true });
  writeFileSync(join(crate, 'build.rs'), 'fn main() {}\n');
  return crate;
}

/** What the crates' C includes of a Mac's own headers. */
function headers() {
  const folder = join(work, 'include');
  mkdirSync(folder);
  const targets = { MAC: 1, OSX: 1, IPHONE: 0, IOS: 0, SIMULATOR: 0, MACCATALYST: 0, TV: 0 };
  const given = {
    'TargetConditionals.h': Object.entries({ ...targets, WATCH: 0, VISION: 0 })
      .map(([name, value]) => `#define TARGET_OS_${name} ${value}`)
      .join('\n'),
    'assert.h': '#define assert(x) ((void)0)\n#define static_assert _Static_assert',
    'string.h': `#include <stddef.h>
void *memcpy(void *, const void *, size_t);
void *memmove(void *, const void *, size_t);
void *memset(void *, int, size_t);
int memcmp(const void *, const void *, size_t);
size_t strlen(const char *);
int strcmp(const char *, const char *);`,
    'stdlib.h': `#include <stddef.h>
void *malloc(size_t);
void *calloc(size_t, size_t);
void *realloc(void *, size_t);
void free(void *);
void abort(void);`,
  };
  for (const [name, text] of Object.entries(given))
    writeFileSync(join(folder, name), `#pragma once\n${text}\n`);
  return folder.replaceAll('\\', '/');
}

execFileSync(clang, ['--version'], { stdio: 'ignore' });
rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });
const include = headers();
const patches = { gpui_platform_apple: apple(), 'mac-notification-sys': notifications() };
const [command = 'check', ...more] = process.argv.slice(2);
const checks = more.some((argument) => /\bchecks\b/.test(argument));
// The crates put in the place of others are in no lock file that is kept.
const lock = join(native, 'Cargo.lock');
const kept = readFileSync(lock);
let ended;
try {
  ended = spawnSync(
    'cargo',
    [
      ...[command, '--lib', '--bin', 'agent-studio', '--target', target],
      ...(checks ? ['--bin', 'native-checks'] : []),
      ...Object.entries(patches).flatMap(([name, path]) => [
        '--config',
        `patch.crates-io.${name}.path="${path.replaceAll('\\', '/')}"`,
      ]),
      ...more,
    ],
    {
      cwd: native,
      stdio: 'inherit',
      env: {
        ...process.env,
        CARGO_TARGET_DIR: join(process.env.CARGO_TARGET_DIR ?? join(native, 'target'), 'macos'),
        [`CC_${variable}`]: clang,
        [`CXX_${variable}`]: tool('clang++'),
        [`AR_${variable}`]: tool('llvm-ar'),
        [`CFLAGS_${variable}`]: `-isystem ${include}`,
        SDKROOT: include,
      },
    },
  );
} finally {
  writeFileSync(lock, kept);
}
process.exitCode = ended.status ?? 1;
