import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  copyFileSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  writeFileSync,
  existsSync,
} from 'node:fs';
import { join } from 'node:path';
import { browserEntry } from './entry.mjs';
import { precompress } from './encoding.mjs';
import { fileURLToPath } from 'node:url';
import { buildSurfaces } from '../surfaces/assets.mjs';
import { buildUsage } from '../usage/assets.mjs';
import { buildAlerts, includePush, integrity } from '../alerts/build.mjs';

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
// Include the identity of the exact module in both its page request and
// the installer's integrity-checked fetch. No second copy of the binary is
// needed in the release directory.
const wasmBytes = readFileSync(join(out, 'studio_bg.wasm'));
const { id: programId, integrity: programIntegrity, script } = browserEntry(wasmBytes);
const files = ['index.html', 'app.js', 'manifest.webmanifest'];
for (const name of files) copyFileSync('web/' + name, join(out, name));
// Optional faces stay outside the Wasm binary and the install manifest.
// Fingerprinted URLs preserve the offline cache across unrelated app updates.
const fonts = {};
for (const name of readdirSync('assets/fonts').sort()) {
  if (!/\.(ttf|otf)$/.test(name)) continue;
  const bytes = readFileSync(join('assets/fonts', name));
  const id = createHash('sha256').update(bytes).digest('hex').slice(0, 16);
  const file = 'font-' + id + '-' + name;
  fonts[name] = file;
  writeFileSync(join(out, file), bytes);
  precompress(out, file, bytes);
}
writeFileSync(
  join(out, 'appearance.js'),
  readFileSync('web/appearance.js', 'utf8').replace('__FONT_FILES__', JSON.stringify(fonts)),
);
files.push('appearance.js');
for (const name of ['apple-touch-icon.png', 'icon-192.png', 'icon-512.png']) {
  copyFileSync('../static/icons/' + name, join(out, name));
  files.push(name);
}
// Static programs only. The app supplies content at runtime over the private
// frame channel, so neither a document nor a chat is in the install manifest.
files.push(...(await buildSurfaces(out)));
files.push(...buildUsage(out, bindgen));
// Same Rust grammar as native. Keep the standalone worker independent of
// the large application module and use the regular offline integrity cache.
cargo('build', '--release', '--target', target, '--locked', '--example', 'source_index');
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
    'source-index',
    join(root, target, 'release', 'examples', 'source_index.wasm'),
  ],
  { stdio: 'inherit' },
);
copyFileSync('web/source-worker.js', join(out, 'source-worker.js'));
files.push('source-worker.js', 'source-index.js', 'source-index_bg.wasm');
files.push('studio.js', 'studio_bg.wasm');
const worker = readFileSync('web/sw.js', 'utf8').replace(
  '__FONT_FILES__',
  JSON.stringify(Object.values(fonts)),
);
const hash = createHash('sha256').update(worker);
const alerts = await buildAlerts(includePush());
writeFileSync(join(out, 'app.js'), alerts.page + script);
const program = worker.replace('__STUDIO_WASM_ID__', programId) + alerts.worker;
hash.update(alerts.worker);
const resources = {};
for (const file of files) {
  const bytes = file === 'studio_bg.wasm' ? wasmBytes : readFileSync(join(out, file));
  resources[file] = file === 'studio_bg.wasm' ? programIntegrity : integrity(file, bytes);
  hash.update(file).update(bytes);
  if (/\.(js|wasm)$/.test(file)) precompress(out, file, bytes);
}
writeFileSync(
  join(out, 'sw.js'),
  program
    .replace('__VERSION__', hash.digest('hex'))
    .replace('__RESOURCES__', JSON.stringify(resources)),
);
precompress(out, 'sw.js', readFileSync(join(out, 'sw.js')));
console.log('Built', out);
