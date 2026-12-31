// node scripts/release/package.mjs <folder for the builds>
//
// The Windows installers a release brings, built from the commit this checkout is at and nothing else in it: a copy of that commit
// gets its own packages from npm and builds there. They are not signed yet, which publish.ts does as they go out, so nothing that a
// build runs ever has the key. It leaves them in artifacts/release/packages/windows (built.ts).
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import os from 'node:os';
import { join, resolve } from 'node:path';
import { alone, forget, record } from './built.ts';

const root = resolve(import.meta.dirname, '../..');
const [builds] = process.argv.slice(2);
if (!builds) throw new Error('Pass the folder for the builds.');
const work = resolve(builds, 'package');
const source = join(work, 'source');
const target = join(work, 'target');
const packages = join(root, 'artifacts/release/packages');
const out = join(packages, 'windows');

await alone(work);
await alone(packages);

// What Windows and the compilers need of this shell, and nothing it has set for anything else: no key, no other compiler.
const needs =
  /^(PATH|PATHEXT|COMSPEC|SYSTEMROOT|SYSTEMDRIVE|WINDIR|TEMP|TMP|OS|USERPROFILE|HOMEDRIVE|HOMEPATH|APPDATA|LOCALAPPDATA|PROGRAMDATA|PROGRAMFILES.*|PROGRAMW6432|COMMONPROGRAM.*|NUMBER_OF_PROCESSORS|PROCESSOR_.*|CARGO_HOME|CARGO_BUILD_JOBS|RUSTUP_HOME)$/i;
const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => needs.test(key)));
const run = (command, args, more) =>
  execFileSync(command, args, { stdio: 'inherit', windowsHide: true, cwd: source, env, ...more });

const git = ['-c', 'advice.detachedHead=false'];
const head = { cwd: root, env, encoding: 'utf8', windowsHide: true };
const commit = execFileSync('git', ['rev-parse', 'HEAD'], head).trim();
forget(out);
rmSync(source, { recursive: true, force: true, maxRetries: 5 });
mkdirSync(work, { recursive: true });
// Its files are as new as they are here, by which Cargo knows what to build again: only what is not the app's own stays built.
run('git', ['clone', '-q', '--shared', '--no-checkout', root, source], { cwd: root });
run('git', [...git, 'checkout', '-q', commit]);
// npm as Node brings it: Windows starts no .cmd without a shell.
const npm = join(process.execPath, '../node_modules/npm/bin/npm-cli.js');
run(process.execPath, [npm, 'ci', '--no-audit', '--no-fund']);

// A program carries the paths of what it was built from. The packages Cargo loads and Rust's own library lie in the folder of whoever
// builds.
const flags = [
  `--remap-path-prefix=${os.homedir()}=home`,
  `--remap-path-prefix=${source}=agent-studio`,
  `--remap-path-prefix=${target}=target`,
];
run(process.execPath, ['scripts/native-package.mjs', '--bundles', 'nsis,msi', '--no-sign'], {
  env: { ...env, CARGO_TARGET_DIR: target, CARGO_ENCODED_RUSTFLAGS: flags.join('\x1f') },
});

const user = os.userInfo().username;
const program = readFileSync(join(target, 'release/agent-studio.exe'));
for (const encoding of ['utf8', 'utf16le'])
  if (program.includes(Buffer.from(user, encoding)))
    throw new Error(`The program names ${user}, who builds it.`);

const { version } = JSON.parse(readFileSync(join(source, 'package.json'), 'utf8'));
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
const installers = ['nsis', 'msi'].map((kind) => {
  const folder = join(target, 'release/bundle', kind);
  const made = readdirSync(folder).filter((file) => file.includes(`_${version}_`));
  const [installer, ...more] = made.filter((file) => /\.(exe|msi)$/.test(file));
  if (!installer || more.length) throw new Error(`Not one ${kind} installer of ${version}.`);
  copyFileSync(join(folder, installer), join(out, installer));
  return installer;
});
record(out, commit, installers);
rmSync(source, { recursive: true, force: true, maxRetries: 5 });
console.log(`installers of ${commit}`);
