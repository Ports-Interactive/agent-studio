import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, readFileSync, writeFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { fileURLToPath } from 'node:url';

process.chdir(fileURLToPath(new URL('..', import.meta.url)));
const target = 'wasm32-unknown-unknown';
const cargo = (...args) => execFileSync('cargo', args, { stdio: 'inherit' });
const root = JSON.parse(
  execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1', '--locked']),
).target_directory;
const version = readFileSync('Cargo.lock', 'utf8').match(
  /name = "wasm-bindgen"\s+version = "([^"]+)"/,
)[1];
const tools = join(root, 'web-tools');
const bindgen = join(
  tools,
  'bin',
  process.platform === 'win32' ? 'wasm-bindgen.exe' : 'wasm-bindgen',
);
if (
  !existsSync(bindgen) ||
  execFileSync(bindgen, ['--version'], { encoding: 'utf8' }).trim() !== 'wasm-bindgen ' + version
) {
  cargo('install', 'wasm-bindgen-cli', '--locked', '--version', version, '--root', tools);
}
cargo('build', '--release', '--target', target, '--locked');
const out = 'target/web';
mkdirSync(out, { recursive: true });
execFileSync(
  bindgen,
  [
    '--target',
    'web',
    '--no-typescript',
    '--remove-name-section',
    '--remove-producers-section',
    '--out-dir',
    out,
    '--out-name',
    'studio',
    join(root, target, 'release', 'studio-gpui.wasm'),
  ],
  { stdio: 'inherit' },
);
const files = ['index.html', 'app.js', 'manifest.webmanifest'];
for (const name of files) copyFileSync('web/' + name, join(out, name));
for (const name of ['apple-touch-icon.png', 'icon-192.png', 'icon-512.png']) {
  copyFileSync('../static/icons/' + name, join(out, name));
  files.push(name);
}
files.push('studio.js', 'studio_bg.wasm');
const worker = readFileSync('web/sw.js', 'utf8');
const hash = createHash('sha256').update(worker);
for (const file of files) {
  const bytes = readFileSync(join(out, file));
  hash.update(file).update(bytes);
  if (/\.(js|wasm)$/.test(file)) writeFileSync(join(out, file + '.gz'), gzipSync(bytes));
}
writeFileSync(
  join(out, 'sw.js'),
  worker.replace('__VERSION__', hash.digest('hex')).replace('__RESOURCES__', JSON.stringify(files)),
);
writeFileSync(join(out, 'sw.js.gz'), gzipSync(readFileSync(join(out, 'sw.js'))));
console.log('Built', out);
