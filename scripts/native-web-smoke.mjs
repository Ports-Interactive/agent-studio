// Native check of web content in the 2.0 window (docs/MIGRATION-2.0.md, ticket 5): real windows on
// a Windows desktop of their own (hidden-desktop.mjs), with artifacts, visuals, screens, a model and
// a video in web views beneath them, and what a user does sent as the system sends it. Colors, the
// pointer, the keyboard, the wheel, stills under dialogs and out of sight, whether pages made with the
// kit follow another look, how a long chat of visuals scrolls, a visual that its reply takes along, what
// the files of a reply do, how soon a video plays once it is pressed, and how long a photo of 24
// megapixels takes to show
// (native/pictures/window/checks.rs).
//
//   node scripts/native-web-smoke.mjs [frame] [colors] [pages] [made] [chat] [files] [photo] [pace]
//     [--scale 1.5] [--built]
//
// `pace` measures frames: run it with nothing else at work on the computer. NATIVE_PROFILE=dev runs what
// the picture check built with it (native/pictures/compare.mjs), for what is not measured.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { makeSamples } from '../native/pictures/samples.mjs';
import { hiddenDesktop } from './hidden-desktop.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const root = resolve(import.meta.dirname, '..');
const target = process.env.CARGO_TARGET_DIR ?? join(root, 'native/target');
const profile = process.env.NATIVE_PROFILE ?? 'pictures';
const out = join(root, 'artifacts/native-web-qa');
const args = process.argv.slice(2);
const at = args.indexOf('--scale');
const scale = at < 0 ? '1.5' : args.splice(at, 2)[1];
const built = args.includes('--built');
const checks = args.filter((name) => name !== '--built');
/** How long it may all take, in milliseconds. */
const LONGEST = 180_000;

if (!built)
  execFileSync(
    'cargo',
    ['build', '--profile', profile, '--features', 'pictures,checks', '--bin', 'native-checks'],
    { cwd: join(root, 'native'), stdio: 'inherit' },
  );
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
writeFileSync(join(out, 'none.json'), '[]');
const desktop = hiddenDesktop({ ...process.env, NATIVE_SAMPLES: await makeSamples() });
try {
  const folder = profile === 'dev' ? 'debug' : profile;
  const program = join(target, folder, 'native-checks.exe').replaceAll('/', '\\');
  const given = [join(out, 'none.json'), out, scale, ...checks];
  const id = await desktop.start(program, join(root, 'native'), given);
  const runs = () => {
    try {
      return process.kill(id, 0);
    } catch {
      return false;
    }
  };
  const deadline = Date.now() + LONGEST;
  while (runs() && Date.now() < deadline) await new Promise((next) => setTimeout(next, 100));
  if (runs()) process.kill(id);
} finally {
  desktop.close();
}
const log = readFileSync(join(out, 'window.log'), 'utf8').trimEnd();
console.log(log);
assert(log.endsWith('all went well'), 'something did not go well');
