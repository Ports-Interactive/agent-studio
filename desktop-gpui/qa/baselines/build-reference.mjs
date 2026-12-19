// Build only a disposable unbundled reference. Run npm.cmd run build in
// the checkout first. --stage prepares and verifies sources without compiling.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { join, resolve, dirname, basename } from 'node:path';
import { execFileSync } from 'node:child_process';
import {
  directories,
  environment,
  fresh,
  newIdentifier,
  out,
  profile,
  root,
  title,
} from './isolation.mjs';

const run = (cmd, args, options = {}) =>
  execFileSync(cmd, args, {
    cwd: root,
    windowsHide: true,
    encoding: 'utf8',
    maxBuffer: 128 * 1024 * 1024,
    ...options,
  });
const read = (f) => fs.readFileSync(f, 'utf8').replaceAll('\r\n', '\n');
const stage = fresh('tauri-build-');
const app = join(stage, 'src-tauri');
const manifest = join(app, 'Cargo.toml');
const lab = join(stage, 'dirs');
const cargo = ['--manifest-path', manifest];
const target = join(out, 'tauri-target');
const env = { ...process.env, CARGO_TARGET_DIR: target, CARGO_BUILD_JOBS: '4' };
delete env.TAURI_CONFIG;
const identifier = newIdentifier();
console.log('Isolated sources', stage);
fs.accessSync(join(root, 'build', 'index.html'));
const files = run('git', [
  'ls-files',
  '-z',
  '--',
  'src-tauri',
  'src/lib/artifact-preview.html',
  'src/lib/folder-icons.json',
])
  .split('\0')
  .filter(Boolean);
for (const f of files) {
  assert(!f.split('/').includes('..'));
  const from = join(root, f);
  assert(fs.lstatSync(from).isFile());
  fs.mkdirSync(dirname(join(stage, f)), { recursive: true });
  fs.copyFileSync(from, join(stage, f), fs.constants.COPYFILE_EXCL);
}
fs.cpSync(join(root, 'build'), join(stage, 'build'), {
  recursive: true,
  force: false,
  errorOnExist: true,
});
const metadata = JSON.parse(
  run(
    'cargo',
    [
      'metadata',
      '--locked',
      '--offline',
      '--format-version',
      '1',
      '--filter-platform',
      'x86_64-pc-windows-msvc',
      ...cargo,
    ],
    { env },
  ),
);
const source = metadata.packages.filter((p) => p.name === 'dirs');
assert.equal(source.length, 1);
assert.equal(source[0].version, '6.0.0');
fs.cpSync(dirname(source[0].manifest_path), lab, {
  recursive: true,
  force: false,
  errorOnExist: true,
});
const win = join(lab, 'src', 'win.rs');
const known = { profile: 'home', local_app_data: 'local', roaming_app_data: 'roaming' };
const winSource = read(win).replace(
  /dirs_sys::known_folder_(\w+)\(\)/g,
  (_, kind) => 'reference_folder(' + JSON.stringify(known[kind] ?? kind) + ')',
);
assert(!winSource.includes('dirs_sys::'));
for (const name of Object.values(known))
  assert(winSource.includes('reference_folder("' + name + '")'));
fs.writeFileSync(win, winSource + '\n' + directories() + '\n');
function replace(file, start, end, body) {
  const full = join(app, file),
    data = read(full);
  const at = data.indexOf(start);
  assert(at >= 0 && at === data.lastIndexOf(start), file + ' start ' + start);
  const after = end ? data.indexOf(end, at + start.length) : at + start.length;
  assert(after > at, file + ' end ' + end);
  fs.writeFileSync(full, data.slice(0, at) + body + data.slice(after));
}
const windows = "[target.'cfg(windows)'.dependencies]\n";
replace('Cargo.toml', windows, null, windows + 'dirs = "6"\n');
fs.appendFileSync(manifest, '\n[patch.crates-io]\ndirs = { path = "../dirs" }\n');
replace(
  'src/main.rs',
  'fn main() {',
  null,
  'fn main() {\n    let _ = dirs::home_dir().expect("Missing isolated test home");\n' +
    '    if !std::env::args_os().skip(1).all(|a| a=="--check-startup") { std::process::exit(85); }',
);
const context = 'let mut context = tauri::generate_context!();';
replace(
  'src/lib.rs',
  context,
  null,
  context +
    '\n    if context.config().identifier != "' +
    identifier +
    '" { std::process::exit(86); }',
);
replace(
  'src/startup.rs',
  '    fn local_data()',
  '    fn verify_root(',
  "    fn local_data() -> Result<PathBuf, &'static str> { dirs::data_local_dir().ok_or(UNVERIFIED) }\n\n",
);
replace(
  'src/relay/credentials.rs',
  '#[cfg(windows)]\nmod windows {',
  '#[cfg(all(test, windows))]',
  [
    'pub(super) fn load(_: &str) -> Result<Option<Pairing>, String> { Ok(None) }',
    'pub(super) fn save(_: &str, _: &Pairing) -> Result<(), String> { Err("QA".into()) }',
    'pub(super) fn remove(_: &str) -> Result<(), String> { Err("QA".into()) }',
    '',
    '',
  ].join('\n'),
);
replace(
  'src/wsl.rs',
  'async fn list(args:',
  'pub async fn discover(',
  'async fn list(_: &[&str]) -> Result<Option<Vec<String>>, String> { Ok(None) }\n\n',
);
replace(
  'src/providers.rs',
  'fn search_dirs()',
  'pub async fn resolve(provider:',
  'fn search_dirs() -> Vec<PathBuf> { vec![dirs::home_dir().unwrap().parent().unwrap().join("commands")] }\n',
);
replace(
  'src/notifications.rs',
  'fn prepare(app:',
  'fn chime()',
  'fn prepare(_: &tauri::AppHandle) -> Result<(),String> { Err("Isolated QA".into()) }\n\n',
);
const cfg = join(app, 'tauri.conf.json');
const config = JSON.parse(read(cfg));
config.productName = title;
config.identifier = identifier;
Object.assign(config.app.windows[0], {
  title,
  width: 1200,
  height: 760,
  additionalBrowserArgs:
    '--remote-debugging-port=0 --remote-debugging-address=127.0.0.1 --disable-background-networking --no-first-run',
});
fs.writeFileSync(cfg, JSON.stringify(config, null, 2) + '\n');
const actual = JSON.parse(
  run(
    'cargo',
    [
      'metadata',
      '--offline',
      '--format-version',
      '1',
      '--filter-platform',
      'x86_64-pc-windows-msvc',
      ...cargo,
    ],
    { env },
  ),
);
assert.deepEqual(
  actual.packages.filter((p) => p.name === 'dirs').map((p) => resolve(p.manifest_path)),
  [join(lab, 'Cargo.toml')],
);
const before = new Set(metadata.packages.filter((p) => p.name !== 'dirs').map((p) => p.id));
assert.deepEqual(
  new Set(actual.packages.filter((p) => p.name !== 'dirs').map((p) => p.id)),
  before,
);
console.log(
  'Q.A. path resolution verified, unchanged locked dependency set, original 1.x Svelte build.',
);
if (process.argv.includes('--stage')) process.exit(0);
run(
  'cargo',
  [
    'build',
    '--release',
    '--offline',
    '--locked',
    '--features',
    'tauri/custom-protocol',
    '--bin',
    'agent-studio',
    ...cargo,
  ],
  { env, stdio: 'inherit' },
);
const exe = join(stage, 'desktop-qa.exe');
fs.copyFileSync(join(target, 'release', 'agent-studio.exe'), exe, fs.constants.COPYFILE_EXCL);
const dir = profile();
const child = environment(dir);
const check = (env) => run(exe, ['--check-startup'], { cwd: dir, env, stdio: 'pipe' });
assert.throws(
  () => check({ ...child, STUDIO_REFERENCE_ROOT: '' }),
  (e) => e.status === 84,
);
assert.throws(
  () => check({ ...child, USERPROFILE: join(dir, 'tmp') }),
  (e) => e.status === 84,
);
check(child);
assert(fs.statSync(join(dir, 'local', identifier)).isDirectory());
assert.deepEqual(fs.readdirSync(join(dir, 'local')), [identifier]);
fs.writeFileSync(
  join(stage, 'fixture.json'),
  JSON.stringify(
    {
      identifier,
      exe: basename(exe),
      title,
      source: run('git', ['rev-parse', 'HEAD:src-tauri']).trim(),
      version: config.version,
    },
    null,
    2,
  ),
  { flag: 'wx' },
);
console.log('Ready', stage);
