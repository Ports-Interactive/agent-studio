// How far apart one shot's two pictures are, worked out beside others' by the workers of compare.mjs.
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { isMainThread, parentPort, workerData } from 'node:worker_threads';
import { readPng, writePng } from './png.mjs';

/** How far, in pixels, what a scene names may be from where 1.x has it: half of one of the
 * display's, since GPUI lays out what opens over the window from a whole one, and the 64th of one
 * it rounds a length to. */
const PLACE = 0.35;
/** How far apart it may look, a channel at a time from 0 to 255, and how much of it far apart. */
const MEAN = 4.6;
const FAR = 0.04;
/** How far a tone that fills some of it may be from one of 1.x's. */
const TONE = 4;
/** How large the squares are, in pixels, that the whole picture of a window is compared by, and how
 * far apart one may look: a missing icon is more, and letters a hair apart are less. */
const SQUARE = 16;
const SQUARE_MEAN = 13;
/** How large the places are, in pixels of the display, in which something small shows that only one of
 * the pictures has, how little may show in one that is plain, how much in the other, and how far
 * around it is plain: an edge a pixel over is no more than that. One place alone is a speck. */
const BIT = 8;
const PLAIN = 9;
const DRAWN = 26;
const AROUND = 3;
/** How large the places are, in pixels, that its letters are told apart by, how many edges tell what
 * those are there, and in how many places they may be of the other kind: a picture has colors too. */
const LETTERS = [96, 48];
const EDGES = 80;
const OTHERS = 8;

const { out, all } = workerData ?? {};
/** The scale of the display the shot is taken on, of which a worker compares one at a time. */
let scale = 1;

/** Which of a picture's own pixels a place begins at. */
const pixels = (value) => Math.round(value * scale - 0.001);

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
  const own = [pixels(two[0]), pixels(two[1])];
  const looks = apartFrom(page, native, one, two, own);
  if (!looks || (looks.mean <= MEAN && looks.far <= FAR)) return looks;
  // Two places as good as the same can lie on both sides of a half, where one picture draws it a
  // pixel on: the part is what lies where the page has it, too.
  const near = (at) => Math.abs(one[at] - two[at]) <= PLACE;
  const theirs = [0, 1].map((at) => (near(at) ? pixels(one[at]) : own[at]));
  const others = [theirs, [own[0], theirs[1]], [theirs[0], own[1]]]
    .filter(([x, y]) => x !== own[0] || y !== own[1])
    .map((from) => apartFrom(page, native, one, two, from));
  return others.reduce((best, next) => (next && next.mean < best.mean ? next : best), looks);
}

/** The same with the native side's part taken from `at` in its picture. */
function apartFrom(page, native, one, two, at) {
  // What stands out of it, such as a focus ring, belongs to it too.
  const around = pixels(5);
  const width = Math.min(pixels(one[2]), pixels(two[2])) + around * 2;
  const height = Math.min(pixels(one[3]), pixels(two[3])) + around * 2;
  const from = [[pixels(one[0]), pixels(one[1])], at].map(([x, y]) => [x - around, y - around]);
  let sum = 0;
  let far = 0;
  let count = 0;
  // How much each stands out from the background, which says whether text is bolder.
  const ink = [0, 0];
  const place = (picture, side, x, y) => {
    const [column, row] = [from[side][0] + x, from[side][1] + y];
    if (column < 0 || row < 0 || column >= picture.width || row >= picture.height) return -1;
    return (row * picture.width + column) * 4;
  };
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const [first, second] = [place(page, 0, x, y), place(native, 1, x, y)];
      if (first < 0 || second < 0) continue;
      let worst = 0;
      for (let c = 0; c < 3; c++) {
        const [a, b] = [page.data[first + c], native.data[second + c]];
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

/** Where in the whole of two pictures they look far apart: squares that do, those that touch as one
 * place, each with how far apart its worst looks. Those an area of `meant` reaches are left out, and
 * `tell` hears why. */
function places(page, native, meant, tell) {
  const side = Math.round(SQUARE * scale);
  const [across, down] = [Math.ceil(page.width / side), Math.ceil(page.height / side)];
  const means = new Float64Array(across * down);
  for (let row = 0; row < down; row++)
    for (let column = 0; column < across; column++) {
      const [right, bottom] = [
        Math.min(page.width, (column + 1) * side),
        Math.min(page.height, (row + 1) * side),
      ];
      let sum = 0;
      for (let y = row * side; y < bottom; y++)
        for (let x = column * side; x < right; x++)
          for (let c = 0; c < 3; c++) {
            const at = (y * page.width + x) * 4 + c;
            sum += Math.abs(page.data[at] - native.data[at]);
          }
      const mean = sum / ((right - column * side) * (bottom - row * side) * 3);
      const own = mean > SQUARE_MEAN && meantAt(meant, column * side, row * side, right, bottom);
      if (own) tell(own.why);
      else means[row * across + column] = mean;
    }
  const far = new Set([...means.keys()].filter((at) => means[at] > SQUARE_MEAN));
  return together(far, across)
    .map(({ own, lies }) => ({
      place: lies.map((squares) => Math.round((squares * side) / scale)),
      worst: Math.max(...own.map((at) => means[at])),
    }))
    .sort((a, b) => b.worst - a.worst);
}

/** Whether an area of `meant` reaches the place from `left` and `top` to `right` and `bottom`, in
 * pixels of the display: which one. */
function meantAt(meant, left, top, right, bottom) {
  const reaches = (from, length, begin, end) =>
    begin < (from + length) * scale && end > from * scale;
  return meant.find(
    ({ at: [x, y, width, height] }) =>
      reaches(x, width, left, right) && reaches(y, height, top, bottom),
  );
}

/** Joins the `places` that touch, of `across` in a row: how many each is, and where it lies in all. */
function together(places, across) {
  const seen = new Set();
  const found = [];
  for (const start of places) {
    if (seen.has(start)) continue;
    const own = [start];
    seen.add(start);
    for (const at of own) {
      const [column, row] = [at % across, Math.floor(at / across)];
      for (let y = row - 1; y <= row + 1; y++)
        for (let x = Math.max(0, column - 1); x <= Math.min(across - 1, column + 1); x++) {
          const next = y * across + x;
          if (seen.has(next) || !places.has(next)) continue;
          seen.add(next);
          own.push(next);
        }
    }
    const columns = own.map((at) => at % across);
    const rows = own.map((at) => Math.floor(at / across));
    const [left, top] = [Math.min(...columns), Math.min(...rows)];
    found.push({
      own,
      lies: [left, top, Math.max(...columns) - left + 1, Math.max(...rows) - top + 1],
    });
  }
  return found;
}

/** Where one picture is plain and the other has something small, which is too little for a square's
 * mean. What an area of `meant` reaches is left out, and `tell` hears why. */
function lone(page, native, meant, tell) {
  const [across, down] = [page.width, page.height].map((length) => Math.floor(length / BIT));
  /** How far apart the darkest and the brightest of a place are, a channel at a time. */
  const shows = ({ data, width, height }, column, row, around = 0) => {
    const [left, top] = [column, row].map((at) => Math.max(0, at * BIT - around));
    const right = Math.min(width, (column + 1) * BIT + around);
    const bottom = Math.min(height, (row + 1) * BIT + around);
    let most = 0;
    for (let c = 0; c < 3; c++) {
      let [dark, bright] = [255, 0];
      for (let y = top; y < bottom; y++)
        for (let x = left; x < right; x++) {
          const value = data[(y * width + x) * 4 + c];
          if (value < dark) dark = value;
          if (value > bright) bright = value;
        }
      most = Math.max(most, bright - dark);
    }
    return most;
  };
  const only = { '1.x': new Set(), 'the window': new Set() };
  for (let row = 0; row < down; row++)
    for (let column = 0; column < across; column++) {
      const [theirs, ours] = [shows(page, column, row), shows(native, column, row)];
      if (Math.min(theirs, ours) > PLAIN || Math.max(theirs, ours) < DRAWN) continue;
      const [plain, whose] = theirs < ours ? [page, 'the window'] : [native, '1.x'];
      if (shows(plain, column, row, AROUND) <= PLAIN) only[whose].add(row * across + column);
    }
  return Object.entries(only).flatMap(([whose, places]) =>
    together(places, across)
      .filter(({ own }) => own.length > 1)
      .filter(({ lies: [left, top, width, height] }) => {
        const own = meantAt(
          meant,
          ...[left, top, left + width, top + height].map((at) => at * BIT),
        );
        if (own) tell(own.why);
        return !own;
      })
      .map(
        ({ lies }) =>
          `only ${whose} has something at ${lies.map((at) => Math.round((at * BIT) / scale)).join(' ')}`,
      ),
  );
}

/** The share of what stands out in each place of a picture that has colored edges, as ClearType gives
 * letters, and those on a layer that something shows through have not. None where little does. */
function colored(picture) {
  const [wide, high] = LETTERS.map((length) => Math.round(length * scale));
  const across = Math.ceil(picture.width / wide);
  const [edges, own] = [1, 2].map(() => new Uint32Array(across * Math.ceil(picture.height / high)));
  const { data, width, height } = picture;
  for (let row = 0; row < height; row++)
    for (let column = 1; column < width; column++) {
      const at = (row * width + column) * 4;
      const [red, green, blue] = [
        data[at] - data[at - 4],
        data[at + 1] - data[at - 3],
        data[at + 2] - data[at - 2],
      ];
      const [least, most] = [Math.min(red, green, blue), Math.max(red, green, blue)];
      if (most < 24 && least > -24) continue;
      const place = Math.floor(row / high) * across + Math.floor(column / wide);
      edges[place]++;
      if (most - least > 40) own[place]++;
    }
  return Array.from(edges, (count, at) => (count < EDGES ? undefined : own[at] / count));
}

/** Where the letters of a window have colored edges in one picture and gray ones in the other, which
 * looks too much the same for its squares to tell. */
function lettering(page, native) {
  const [theirs, ours] = [colored(page), colored(native)];
  const across = Math.ceil(page.width / Math.round(LETTERS[0] * scale));
  const found = { gray: [], colored: [] };
  for (const [at, share] of theirs.entries()) {
    const own = ours[at];
    if (share < 0.2 && own > share + 0.3) found.gray.push(at);
    else if (own < 0.2 && share > own + 0.3) found.colored.push(at);
  }
  return Object.entries(found)
    .filter(([, places]) => places.length >= OTHERS)
    .map(([kind, places]) => {
      const columns = places.map((at) => (at % across) * LETTERS[0]);
      const rows = places.map((at) => Math.floor(at / across) * LETTERS[1]);
      const from = `${Math.min(...columns)} ${Math.min(...rows)}`;
      const to = `${Math.max(...columns) + LETTERS[0]} ${Math.max(...rows) + LETTERS[1]}`;
      return `letters: 1.x's are ${kind} in ${places.length} places from ${from} to ${to}`;
    });
}

/** A part's edges in the picture's own pixels, and what color each pixel in it is. */
function part(picture, [x, y, width, height]) {
  return {
    top: Math.max(0, pixels(y)),
    left: Math.max(0, pixels(x)),
    bottom: Math.min(picture.height, pixels(y + height)),
    right: Math.min(picture.width, pixels(x + width)),
    at: (row, column) => picture.data.readUInt32BE((row * picture.width + column) * 4) >>> 8,
  };
}

/** How much of a part each color fills. */
function counted(picture, place) {
  const { top, left, bottom, right, at } = part(picture, place);
  const count = new Map();
  for (let row = top; row < bottom; row++)
    for (let column = left; column < right; column++) {
      const color = at(row, column);
      count.set(color, (count.get(color) ?? 0) + 1);
    }
  return { count, size: Math.max(0, bottom - top) * Math.max(0, right - left) };
}

/** The colors that fill at least `least` of a part: from a hundredth, never the edges of anything. */
const tones = ({ count, size }, least = 0.01) =>
  [...count].filter(([, share]) => share > size * least).map(([color]) => color);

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

/** What is out of place in a shot, how far apart its worst part looks, what `--all` tells, and why
 * something in it is meant to differ. */
async function compared(shot) {
  const row = { notes: [], mean: 0, told: [], meant: [] };
  ({ scale } = shot);
  const meant = (shot.differs ?? []).filter(({ shots }) => !shots || shots.includes(shot.name));
  const tell = (why) => {
    if (!row.meant.includes(why)) row.meant.push(why);
  };
  try {
    const read = async (side, kind) => readFile(join(out, side, `${shot.file}.${kind}`));
    const named = await Promise.all(['page', 'native'].map((side) => read(side, 'json')));
    const [page, native] = named.map((text) => JSON.parse(text));
    const pictures = await Promise.all(['page', 'native'].map((side) => read(side, 'png')));
    const [one, two] = pictures.map(readPng);
    await writeFile(join(out, 'difference', `${shot.file}.png`), writePng(difference(one, two)));
    // The native side names each of its controls, whether or not the page's scene does.
    for (const name of Object.keys(page)) {
      const own = meant.find(({ names }) => names?.includes(name));
      if (own) {
        tell(own.why);
        continue;
      }
      if (!native[name]) {
        // What is out of sight is not drawn here, and 1.x's page has it all the same.
        if (!shot.beyond?.includes(name)) row.notes.push(`${name}: only 1.x has it`);
        continue;
      }
      const moved = page[name].map((value, at) => native[name][at] - value);
      const looks = apart(one, two, page[name], native[name]);
      if (!looks) {
        if (!shot.beyond?.includes(name)) row.notes.push(`${name}: outside the picture`);
        continue;
      }
      row.mean = Math.max(row.mean, looks.mean);
      const numbers = `mean ${looks.mean.toFixed(2)}, far ${(looks.far * 100).toFixed(2)}%, ink ${looks.ink.toFixed(3)}`;
      if (moved.some((value) => Math.abs(value) > PLACE)) {
        const [x, y, width, height] = moved.map((value) => +value.toFixed(2));
        row.notes.push(`${name}: x ${x}, y ${y}, width ${width}, height ${height}; ${numbers}`);
      } else if (looks.mean > MEAN || looks.far > FAR) row.notes.push(`${name}: ${numbers}`);
      const [has, wants] = [counted(two, native[name]), counted(one, page[name])];
      const ours = tones(has);
      const hex = (colors) => colors.map((color) => `#${color.toString(16).padStart(6, '0')}`);
      const lacks = strange(tones(wants), ours, tones(has, 0.001), filled(one, page[name]));
      const known = lacks.length && meant.find(({ tones }) => tones?.includes(name));
      if (known) tell(known.why);
      else if (lacks.length) row.notes.push(`${name}: lacks ${hex(lacks)}, has ${hex(ours)}`);
      if (all) row.told.push(`${name}: ${numbers}`);
    }
    // All of a window, so that what nothing names is seen to be there too.
    const areas = meant.filter(({ at }) => at);
    if (shot.whole || all)
      for (const { place, worst } of places(one, two, areas, tell)) {
        const said = `at ${place.join(' ')}: mean ${worst.toFixed(1)}`;
        (shot.whole ? row.notes : row.told).push(said);
      }
    // What is on its way in or out lies on a layer of its own in a browser, until it is there.
    if (shot.whole && shot.steps.at(-1)?.[0] !== 'wait') {
      const small = meant.find(({ bits }) => bits);
      if (small) tell(small.why);
      else row.notes.push(...lone(one, two, areas, tell));
      const others = lettering(one, two);
      const own = others.length && meant.find(({ letters }) => letters);
      if (own) tell(own.why);
      else row.notes.push(...others);
    }
  } catch (error) {
    row.notes.push(error.message);
  }
  return row;
}

if (!isMainThread)
  parentPort.on('message', async (shot) => parentPort.postMessage(await compared(shot)));
