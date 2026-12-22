// Sets the native controls beside 1.x's: draws each scene of scenes.json with both, compares where
// what it names is and how the pictures look, and writes them side by side.
//
//   node native/pictures/compare.mjs [scene…] [--shot name] [--theme dark|light] [--scale 1.5] [--all]
//
// The pictures, their difference and index.html go to artifacts/native-pictures.
import { spawn } from 'node:child_process';
import { mkdir, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { hiddenDesktop } from '../../scripts/hidden-desktop.mjs';
import { readPng, writePng } from './png.mjs';
import { makeSamples } from './samples.mjs';
import { shootPage } from './shoot-page.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const out = resolve(here, '../../artifacts/native-pictures');
/** How far, in pixels, what a scene names may be from where 1.x has it: half of one of the
 * display's, since GPUI lays out what opens over the window from a whole one. */
const PLACE = 0.34;
/** How far apart it may look, a channel at a time from 0 to 255, and how much of it far apart. */
const MEAN = 4.6;
const FAR = 0.04;
/** How long building the native side may take, in milliseconds. */
const BUILD = 15 * 60_000;
/** How far a tone that fills some of it may be from one of 1.x's. */
const TONE = 4;

const args = process.argv.slice(2);
const option = (name) => {
  const at = args.indexOf(`--${name}`);
  return at < 0 ? undefined : args.splice(at, 2)[1];
};
const [onlyShot, onlyTheme] = [option('shot'), option('theme')];
const scale = Number(option('scale') ?? 1.5);
const all = args.includes('--all') && args.splice(args.indexOf('--all'), 1);
const scenes = JSON.parse(await readFile(join(here, 'scenes.json'), 'utf8'));
for (const name of args) if (!scenes[name]) throw new Error(`there is no scene ${name}`);

/** The least a window is, in which 1.x shows what it does on a desktop: narrower ones get the
 * sizes of phones. */
const WINDOW = [1200, 720];

const shots = [];
for (const [as, { size, shots: named, look, themes, of, inWindow }] of Object.entries(scenes)) {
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
        window: size.map((length, at) => Math.max(length, WINDOW[at])),
        name,
        steps,
        theme,
        look,
        inWindow,
      });
    }
}

await rm(out, { recursive: true, force: true });
await mkdir(join(out, 'difference'), { recursive: true });
const drawn = shots.filter(({ inWindow }) => !inWindow);
const shown = shots.filter(({ inWindow }) => inWindow);
if (shown.length) process.env.NATIVE_SAMPLES = await makeSamples();
const began = performance.now();
const [native, problems] = await Promise.all([
  shootNative(),
  shootPage(shots, join(out, 'page'), scale),
]);
if (native) {
  console.log(native);
  process.exit(1);
}
const took = ((performance.now() - began) / 1000).toFixed(1);

/** Runs the native side, whose own output is shown only when it fails. */
async function shootNative() {
  const flags = (process.env.NATIVE_CARGO_ARGS ?? '').split(' ').filter(Boolean);
  // Built as a release is: its shaders are compiled apart from a debug build's.
  const build = ['build', '--quiet', '--profile', 'pictures', ...flags];
  const target = join(process.env.CARGO_TARGET_DIR ?? resolve(here, '../target'), 'pictures');
  for (const [needed, ...what] of [
    [drawn.length, '--features', 'pictures', '--example', 'pictures'],
    [shown.length, '--features', 'checks', '--bin', 'native-checks'],
  ]) {
    const problem = needed && (await run('cargo', [...build, ...what], BUILD));
    if (problem) return problem;
  }
  const sides = [];
  if (drawn.length)
    sides.push(
      run(
        join(target, 'examples/pictures'),
        await given('shots', drawn),
        5_000 + drawn.length * 1000,
      ),
    );
  if (shown.length)
    sides.push(
      show(
        join(target, 'native-checks'),
        await given('shown', shown),
        40_000 + shown.length * 8000,
      ),
    );
  return (await Promise.all(sides)).filter(Boolean).join('\n');
}

/** What the native side is given for some of the shots. */
async function given(name, some) {
  const file = join(out, `${name}.json`);
  await writeFile(file, JSON.stringify(some));
  return [file, join(out, 'native'), String(scale)];
}

/** Runs a program to its end, answering what it said when it failed. */
function run(program, args, longest) {
  return new Promise((done) => {
    const child = spawn(program, args, { cwd: resolve(here, '..') });
    let said = '';
    for (const stream of [child.stdout, child.stderr]) stream.on('data', (part) => (said += part));
    const late = setTimeout(async () => {
      const drawn = await readdir(join(out, 'native')).catch(() => []);
      const next = shots.find(({ file }) => !drawn.includes(`${file}.png`));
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

/** How two pictures of one size differ, four times as strong, for the eye. */
function difference(page, native) {
  const { width, height } = page;
  if (native.width !== width || native.height !== height)
    throw new Error(`${native.width}x${native.height} instead of ${width}x${height}`);
  const data = Buffer.alloc(width * height * 4, 255);
  for (let i = 0; i < data.length; i++)
    if (i % 4 !== 3) data[i] = Math.min(255, Math.abs(page.data[i] - native.data[i]) * 4);
  return { width, height, data };
}

/**
 * How far apart one part looks in both pictures, a channel at a time from 0 to 255, or nothing where
 * neither picture shows it.
 */
function apart(page, native, one, two) {
  const pixels = (value) => Math.round(value * scale);
  // What stands out of it, such as a focus ring, belongs to it too.
  const around = pixels(5);
  const width = Math.min(pixels(one[2]), pixels(two[2])) + around * 2;
  const height = Math.min(pixels(one[3]), pixels(two[3])) + around * 2;
  const from = [one, two].map(([x, y]) => [pixels(x) - around, pixels(y) - around]);
  let sum = 0;
  let far = 0;
  let count = 0;
  // How much each stands out from the background, which says whether text is bolder.
  const ink = [0, 0];
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const at = [page, native].map((picture, side) => {
        const [column, row] = [from[side][0] + x, from[side][1] + y];
        if (column < 0 || row < 0 || column >= picture.width || row >= picture.height) return -1;
        return (row * picture.width + column) * 4;
      });
      if (at[0] < 0 || at[1] < 0) continue;
      let worst = 0;
      for (let c = 0; c < 3; c++) {
        const [a, b] = [page.data[at[0] + c], native.data[at[1] + c]];
        sum += Math.abs(a - b);
        worst = Math.max(worst, Math.abs(a - b));
        ink[0] += Math.abs(a - page.data[c]);
        ink[1] += Math.abs(b - page.data[c]);
      }
      if (worst > 48) far++;
      count++;
    }
  if (!count) return;
  return { mean: sum / (count * 3), far: far / count, ink: ink[1] / Math.max(1, ink[0]) };
}

/** A part's edges in the picture's own pixels, and what color each pixel in it is. */
function part(picture, [x, y, width, height]) {
  const pixels = (value) => Math.round(value * scale);
  return {
    top: Math.max(0, pixels(y)),
    left: Math.max(0, pixels(x)),
    bottom: Math.min(picture.height, pixels(y + height)),
    right: Math.min(picture.width, pixels(x + width)),
    at: (row, column) => picture.data.readUInt32BE((row * picture.width + column) * 4) >>> 8,
  };
}

/** The colors that fill at least `least` of a part: from a hundredth, never the edges of anything. */
function tones(picture, place, least = 0.01) {
  const { top, left, bottom, right, at } = part(picture, place);
  const count = new Map();
  for (let row = top; row < bottom; row++)
    for (let column = left; column < right; column++) {
      const color = at(row, column);
      count.set(color, (count.get(color) ?? 0) + 1);
    }
  const all = Math.max(0, bottom - top) * Math.max(0, right - left);
  return [...count].filter(([, share]) => share > all * least).map(([color]) => color);
}

/** How long a line one pixel wide is that no letter draws, along and down. */
const LINE = [6, 24];

/** The colors a part has in a line or in an area two pixels each way: what no fringe is that
 * ClearType gives a letter. */
function filled(picture, place) {
  const { top, left, bottom, right, at } = part(picture, place);
  const colors = new Set();
  const lines = (outer, from, to, long, color) => {
    for (let start = from, end; start < to; start = end) {
      for (end = start + 1; end < to && color(outer, end) === color(outer, start);) end++;
      if (end - start >= long) colors.add(color(outer, start));
    }
  };
  for (let row = top; row < bottom; row++) lines(row, left, right, LINE[0], at);
  for (let column = left; column < right; column++)
    lines(column, top, bottom, LINE[1], (across, down) => at(down, across));
  for (let row = top; row < bottom - 1; row++)
    for (let column = left; column < right - 1; column++) {
      const color = at(row, column);
      if (
        at(row, column + 1) === color &&
        at(row + 1, column) === color &&
        at(row + 1, column + 1) === color
      )
        colors.add(color);
    }
  return colors;
}

/** The tones one part has that the other has nowhere near, seldom as they may be, nor any mix of two
 * of its own, as the edges of text and corners are. A tone that fills nothing is the fringe of a
 * letter, which mixes each channel by itself. */
function strange(tones, others, seldom, filled) {
  const channels = (color) => [color >> 16, (color >> 8) & 255, color & 255];
  const mixed = (tone, from, to) => {
    const across = to.map((value, at) => value - from[at]);
    const length = across.reduce((sum, value) => sum + value * value, 0);
    const along = tone.reduce((sum, value, at) => sum + (value - from[at]) * across[at], 0);
    const share = length ? Math.min(1, Math.max(0, along / length)) : 0;
    return tone.every((value, at) => Math.abs(value - from[at] - across[at] * share) <= TONE);
  };
  const between = (tone, from, to) =>
    tone.every(
      (value, at) =>
        value >= Math.min(from[at], to[at]) - TONE && value <= Math.max(from[at], to[at]) + TONE,
    );
  const all = others.map(channels);
  return tones.filter((color) => {
    const tone = channels(color);
    const same = filled.has(color) ? mixed : between;
    return (
      !seldom.some((other) => mixed(tone, channels(other), channels(other))) &&
      !all.some((from) => all.some((to) => same(tone, from, to)))
    );
  });
}

process.stdout.on('error', () => process.exit(1));
const rows = [];
let wrong = 0;
for (const shot of shots) {
  const row = { ...shot, notes: [], mean: 0 };
  rows.push(row);
  try {
    const read = async (side, kind) => readFile(join(out, side, `${shot.file}.${kind}`));
    const places = await Promise.all(['page', 'native'].map((side) => read(side, 'json')));
    const [page, native] = places.map((text) => JSON.parse(text));
    const pictures = await Promise.all(['page', 'native'].map((side) => read(side, 'png')));
    const [one, two] = pictures.map(readPng);
    await writeFile(join(out, 'difference', `${shot.file}.png`), writePng(difference(one, two)));
    // The native side names each of its controls, whether or not the page's scene does.
    for (const name of Object.keys(page)) {
      if (!native[name]) {
        row.notes.push(`${name}: only 1.x has it`);
        continue;
      }
      const moved = page[name].map((value, at) => native[name][at] - value);
      const looks = apart(one, two, page[name], native[name]);
      if (!looks) {
        row.notes.push(`${name}: outside the picture`);
        continue;
      }
      row.mean = Math.max(row.mean, looks.mean);
      const numbers = `mean ${looks.mean.toFixed(2)}, far ${(looks.far * 100).toFixed(2)}%, ink ${looks.ink.toFixed(3)}`;
      if (moved.some((value) => Math.abs(value) > PLACE)) {
        const [x, y, width, height] = moved.map((value) => +value.toFixed(2));
        row.notes.push(`${name}: x ${x}, y ${y}, width ${width}, height ${height}; ${numbers}`);
      } else if (looks.mean > MEAN || looks.far > FAR) row.notes.push(`${name}: ${numbers}`);
      const [ours, theirs] = [tones(two, native[name]), tones(one, page[name])];
      const hex = (colors) => colors.map((color) => `#${color.toString(16).padStart(6, '0')}`);
      const lacks = strange(theirs, ours, tones(two, native[name], 0.001), filled(one, page[name]));
      if (lacks.length) row.notes.push(`${name}: lacks ${hex(lacks)}, has ${hex(ours)}`);
      if (all) console.log(`    ${name}: ${numbers}`);
    }
  } catch (error) {
    row.notes.push(error.message);
  }
  if (row.notes.length) wrong++;
  console.log(`${row.notes.length ? '✗' : '✓'} ${shot.file.padEnd(44)} ${row.mean.toFixed(2)}`);
  for (const note of row.notes) console.log(`    ${note}`);
}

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
console.log(
  `${shots.length} shots in ${took} s, ${wrong} with something out of place: ${join(out, 'index.html')}`,
);
process.exitCode = wrong || problems.length ? 1 : 0;
