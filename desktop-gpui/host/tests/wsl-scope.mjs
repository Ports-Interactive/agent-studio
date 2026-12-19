// Assemble exactly the scripts used by the compiled host. By default only
// write out files. An explicit distribution runs them in a private namespace.
import { spawn } from 'node:child_process';
import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

const args = process.argv.slice(2);
const runGuest = args.length === 2 && args[0] === '--namespaced' && args[1];
if (args.length && !runGuest) throw Error('Expected --namespaced followed by a WSL distribution');
const host = fileURLToPath(new URL('../', import.meta.url));
const target = join(host, 'target');
await mkdir(target, { recursive: true });
const folder = await mkdtemp(join(target, 'wsl-scope-'));
const build = spawn(
  'cargo',
  [
    'test',
    '--locked',
    '--no-run',
    '--test',
    'journeys',
    '--message-format=json-render-diagnostics',
  ],
  {
    cwd: host,
    env: { ...process.env, TEMP: folder, TMP: folder, TMPDIR: folder },
    stdio: ['ignore', 'pipe', 'inherit'],
  },
);
const status = new Promise((resolve, reject) => {
  build.once('error', reject);
  build.once('close', resolve);
});
const outputs = new Map();
let id;
for await (const line of createInterface({ input: build.stdout })) {
  const item = JSON.parse(line);
  if (item.reason === 'build-script-executed') outputs.set(item.package_id, item.out_dir);
  if (
    item.reason === 'compiler-artifact' &&
    dirname(item.manifest_path) === dirname(join(host, 'Cargo.toml'))
  )
    id = item.package_id;
}
const out = outputs.get(id);
if ((await status) !== 0 || !out) throw Error('Cannot locate the studio-host output.');
const copy = (file, contents) =>
  writeFile(join(folder, file), contents.replaceAll('\r\n', '\n'), { flag: 'wx' });
await copy('scope-transfer.sh', await readFile(join(out, 'scope-transfer.sh'), 'utf8'));
const source = join(out, 'legacy', 'src-tauri', 'src');
const parts = ['wsl-env.sh', 'wsl-share.sh', 'wsl-kill.sh', 'wsl-launch.sh'];
const launch = await Promise.all(parts.map((name) => readFile(join(source, name), 'utf8')));
await copy('scope-launch.sh', launch.join('\n'));
const cancel = await readFile(join(source, 'wsl-cancel.sh'), 'utf8');
await copy('scope-cancel.sh', launch[2] + '\n' + cancel);
await copy('test.sh', await readFile(join(host, 'tests', 'linux-accounts.sh'), 'utf8'));
if (runGuest) {
  const { guest } = await import('./wsl-guest.mjs');
  await guest(runGuest, folder);
} else console.log(folder);
