// Sets the native controls beside 1.x's: draws each scene of scenes.json with both, compares where
// what it names is and how the pictures look, and writes them side by side.
//
//   node native/pictures/compare.mjs [scene…] [--shot name] [--theme dark|light] [--scale 1.5] [--all] [--built]
//
// The pictures, their difference and index.html go to artifacts/native-pictures.
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { readFileSync } from 'node:fs';
import { mkdir, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { Worker } from 'node:worker_threads';
import { hiddenDesktop } from '../../scripts/hidden-desktop.mjs';
import { makeSamples } from './samples.mjs';
import { shootPage } from './shoot-page.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const out = resolve(here, '../../artifacts/native-pictures');
/** Built as a release is, or with NATIVE_PROFILE=dev as the tests are, which takes a moment while a
 * screen is being drawn. */
const profile = process.env.NATIVE_PROFILE ?? 'pictures';
/** How long building the native side may take, in milliseconds. */
const BUILD = 15 * 60_000;
/** How many programs draw the native side at once, each its share of the shots, one after another. */
const PROGRAMS = 5;
/** How many workers compare the pictures at once. */
const WORKERS = 6;

const args = process.argv.slice(2);
const option = (name) => {
  const at = args.indexOf(`--${name}`);
  return at < 0 ? undefined : args.splice(at, 2)[1];
};
const [onlyShot, onlyTheme] = [option('shot'), option('theme')];
const scale = Number(option('scale') ?? 1.5);
const all = args.includes('--all') && args.splice(args.indexOf('--all'), 1);
// With the native side as it was built last, whatever was edited since.
const asBuilt = args.includes('--built') && args.splice(args.indexOf('--built'), 1);
// The controls' scenes, then each area's own (scenes/<area>.json).
const lists = (await readdir(join(here, 'scenes'))).filter((name) => name.endsWith('.json'));
const scenes = {};
for (const list of ['scenes.json', ...lists.map((name) => `scenes/${name}`)])
  for (const [name, scene] of Object.entries(
    JSON.parse(await readFile(join(here, list), 'utf8')),
  )) {
    if (scenes[name]) throw new Error(`two scenes are called ${name}`);
    scenes[name] = scene;
  }
for (const name of args) if (!scenes[name]) throw new Error(`there is no scene ${name}`);

/** The least a window is, in which 1.x shows what it does on a desktop: narrower ones get the
 * sizes of phones. */
const WINDOW = [1200, 720];

const shots = [];
for (const [as, scene_] of Object.entries(scenes)) {
  const { size, shots: named, look, themes, of, inWindow } = scene_;
  if (args.length && !args.includes(as)) continue;
  // Web pages show beneath a window, which only one of the display's has.
  if (inWindow && process.platform !== 'win32') continue;
  // The same scene in another look, under a name of its own.
  const scene = of ?? as;
  for (const [name, steps] of Object.entries(named))
    for (const theme of themes ?? ['dark', 'light']) {
      if ((onlyShot && onlyShot !== name) || (onlyTheme && onlyTheme !== theme)) continue;
      shots.push({
        file: `${as}.${name}.${theme}`,
        scene,
        size,
        window: scene_.window ?? size.map((length, at) => Math.max(length, WINDOW[at])),
        name,
        steps,
        theme,
        look,
        inWindow,
        samples: scene_.samples,
        // The display's scale, where a scene has one of its own.
        scale: scene_.scale ?? scale,
        // The whole window over a workspace (workspaces/<name>.json), beside 1.x's own page.
        app: scene_.app,
        place: scene_.place,
        now: scene_.now,
        // What 1.x's page shows once it has read what it opens with.
        waits: scene_.waits,
        // The connection its page is opened for.
        highlight: scene_.highlight,
        measures: scene_.measures,
        // What a step names that is scrolled out of the picture then.
        beyond: scene_.beyond,
        // What is meant to look otherwise than in 1.x: `why`, the area it is `at` or the `names` of
        // it, or of what has other `tones` alone, whether its `letters` have other edges or its
        // smallest `bits` lie elsewhere, and in which `shots`, if not in all.
        differs: scene_.differs,
        // Whether all of its picture is compared, beside the parts it names.
        whole: scene_.whole,
        // Styles of 1.x's page alone, such as for a part the native window has yet to draw.
        css: scene_.css,
        // What 1.x leaves to its browser, and no page can show: only the native side is drawn.
        alone: scene_.alone,
      });
    }
}

// The version both sides are built as, which a workspace and what a scene names may be of.
const { version } = JSON.parse(await readFile(resolve(here, '../../package.json'), 'utf8'));
const named = (text) => JSON.parse(text.replaceAll('$version', version));
/** A workspace whose `$sample:<file>` are what that file of the samples says. */
const filled = (text) =>
  named(
    text.replace(/"\$sample:([^"]+)"/g, (_, name) =>
      JSON.stringify(readFileSync(join(here, 'samples', name), 'utf8')),
    ),
  );
for (const shot of shots.filter(({ app }) => app)) {
  shot.workspace = filled(await readFile(join(here, `workspaces/${shot.app}.json`), 'utf8'));
  for (const part of ['steps', 'measures'])
    if (shot[part]) shot[part] = named(JSON.stringify(shot[part]));
}

await rm(out, { recursive: true, force: true });
await mkdir(join(out, 'difference'), { recursive: true });
const drawn = shots.filter(({ inWindow }) => !inWindow);
const beside = shots.filter(({ alone }) => !alone);
const shown = shots.filter(({ inWindow }) => inWindow);
if (shots.some(({ inWindow, samples }) => inWindow || samples))
  process.env.NATIVE_SAMPLES = await makeSamples();
const unbuilt = !asBuilt && (await build());
if (unbuilt) {
  console.log(unbuilt);
  process.exit(1);
}
const [began, took] = [performance.now(), []];
/** Notes how long a part of it took once it ends. */
const timed = async (what, part) => {
  const from = performance.now();
  const done = await part;
  took.push(`${what} ${((performance.now() - from) / 1000).toFixed(1)} s`);
  return done;
};
const problems = (
  await Promise.all([
    timed('native', shootNative()),
    timed('page', shootPage(beside, join(out, 'page'))),
  ])
).flat();

/** Builds the native side, answering what went wrong. */
async function build() {
  const flags = (process.env.NATIVE_CARGO_ARGS ?? '').split(' ').filter(Boolean);
  const build = ['build', '--quiet', '--profile', profile, ...flags];
  for (const [needed, ...what] of [
    // With the features the tests are built with, so that both share what is built.
    [drawn.length, '--features', 'pictures,checks', '--example', 'pictures'],
    [shown.length, '--features', 'pictures,checks', '--bin', 'native-checks'],
  ]) {
    const problem = needed && (await run('cargo', [...build, ...what], BUILD));
    if (problem) return problem;
  }
}

/** Runs the native side, whose own output is shown only when it fails. */
async function shootNative() {
  const built = profile === 'dev' ? 'debug' : profile;
  const target = join(process.env.CARGO_TARGET_DIR ?? resolve(here, '../target'), built);
  const sides = [];
  const programs = Math.min(PROGRAMS, drawn.length);
  for (let own = 0; own < programs; own++) {
    const share = drawn.filter((_, at) => at % programs === own);
    const longest = 20_000 + share.length * 4000;
    sides.push(
      run(join(target, 'examples/pictures'), await given(`shots-${own}`, share), longest, share),
    );
  }
  if (shown.length)
    sides.push(
      show(
        join(target, 'native-checks'),
        [...(await given('shown', shown)), String(scale)],
        40_000 + shown.length * 8000,
      ),
    );
  return (await Promise.all(sides)).filter(Boolean);
}

/** What the native side is given for some of the shots. */
async function given(name, some) {
  const file = join(out, `${name}.json`);
  await writeFile(file, JSON.stringify(some));
  return [file, join(out, 'native')];
}

/** Runs a program to its end, answering what it said when it failed, and which of its `share` of the
 * shots it stopped at. */
function run(program, args, longest, share = shots) {
  return new Promise((done) => {
    const child = spawn(program, args, { cwd: resolve(here, '..') });
    let said = '';
    for (const stream of [child.stdout, child.stderr]) stream.on('data', (part) => (said += part));
    const late = setTimeout(async () => {
      const drawn = await readdir(join(out, 'native')).catch(() => []);
      const next = share.find(({ file }) => !drawn.includes(`${file}.png`));
      said += `\nThe native side stopped ${next ? `at ${next.file}` : 'after its last shot'}.`;
      child.kill();
    }, longest);
    child.on('error', (error) => done(error.message));
    child.on('close', (code) => {
      clearTimeout(late);
      done(code ? said || `The native side ended with ${code}.` : '');
    });
  });
}

/** Runs the native side in windows of a desktop that is never shown. */
async function show(program, args, longest) {
  const desktop = hiddenDesktop({
    ...process.env,
    // Colors as they are, whatever profile the display has: the 1.x side is drawn for none.
    GPUI_DISABLE_COLOR_PROFILES: '1',
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--force-color-profile=srgb',
  });
  try {
    const id = await desktop.start(`${program}.exe`, resolve(here, '..'), args);
    return await ended(id, longest);
  } finally {
    desktop.close();
  }
}

/** Waits for the end of a program that showed windows, answering what went wrong. */
async function ended(program, longest) {
  const runs = () => {
    try {
      return process.kill(program, 0);
    } catch {
      return false;
    }
  };
  for (const began = performance.now(); runs(); await new Promise((next) => setTimeout(next, 100)))
    if (performance.now() - began > longest) {
      process.kill(program);
      break;
    }
  const log = await readFile(join(out, 'native/window.log'), 'utf8').catch(() => '');
  return log.trimEnd().endsWith('all went well') ? '' : `In a window: ${log || 'nothing said'}`;
}

process.stdout.on('error', () => process.exit(1));
let wrong = 0;
const rows = await compareAll(beside);
// A busy browser can leave letters a pixel of the display from where its page lays them out: one that
// seems out of place is pictured once more.
const doubted = beside.filter((_, at) => rows[at].notes.length);
if (doubted.length) {
  problems.push(...(await timed('again', shootPage(doubted, join(out, 'page')))));
  for (const row of await compareAll(doubted))
    rows[rows.findIndex(({ file }) => file === row.file)] = row;
}
let meant = 0;
for (const row of rows) {
  if (row.notes.length) wrong++;
  else if (row.meant.length) meant++;
  console.log(`${row.notes.length ? '✗' : '✓'} ${row.file.padEnd(44)} ${row.mean.toFixed(2)}`);
  for (const note of [...row.told, ...row.notes]) console.log(`    ${note}`);
  for (const why of row.meant) console.log(`    on purpose: ${why}`);
}
for (const { file } of shots.filter(({ alone }) => alone))
  console.log(`· ${file.padEnd(44)} drawn by itself`);

/** Each of these shots with how far apart its two pictures are, a few worked out at once
 * (compared.mjs). */
async function compareAll(shots) {
  const done = [];
  let next = 0;
  await Promise.all(
    Array.from({ length: Math.min(WORKERS, shots.length) }, async () => {
      const worker = new Worker(new URL('compared.mjs', import.meta.url), {
        workerData: { out, all: !!all },
      });
      for (let at; (at = next++) < shots.length;) {
        worker.postMessage(shots[at]);
        const [answer] = await once(worker, 'message');
        done[at] = { ...shots[at], ...answer };
      }
      await worker.terminate();
    }),
  );
  return done;
}

await writeFile(
  join(out, 'results.json'),
  JSON.stringify(
    rows.map(({ file, scale, notes, mean, meant }) => ({ file, scale, notes, mean, meant })),
  ),
);
const cell = (side, row) => `<td><img src="${side}/${row.file}.png" width="${row.size[0]}"></td>`;
await writeFile(
  join(out, 'index.html'),
  `<!doctype html><meta charset="utf-8"><title>Native controls beside 1.x's</title>
<style>body{font:13px system-ui;background:#222;color:#ddd}td{padding:4px 8px;vertical-align:top}</style>
<table><tr><th>1.x<th>native<th>difference × 4</tr>${rows
    .map(
      (row) => `<tr><td colspan="3"><b>${row.file}</b> ${row.notes.join('; ')}</tr>
<tr>${cell('page', row)}${cell('native', row)}${cell('difference', row)}</tr>`,
    )
    .join('\n')}</table>`,
);
for (const problem of problems) console.log(problem);
const whole = ((performance.now() - began) / 1000).toFixed(1);
console.log(
  `${shots.length} shots in ${whole} s (${took.join(', ')}), ${wrong} with something out of place and ${meant} that differ only on purpose: ${join(out, 'index.html')}`,
);
process.exitCode = wrong || problems.length ? 1 : 0;
