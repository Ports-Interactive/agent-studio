// The files the viewers' scenes show, made here so that no binary file lives in the repository: images
// of several shapes, a workbook's rows, a document, and a sound.
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { writePng } from './png.mjs';

/** A picture whose pixels `color` gives by where they are, from 0 to 1 across and down. */
function drawn(width, height, color) {
  const data = Buffer.alloc(width * height * 4);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const [r, g, b, a = 255] = color((x + 0.5) / width, (y + 0.5) / height, x, y);
      data.set([r, g, b, a], (y * width + x) * 4);
    }
  return writePng({ width, height, data });
}

const mix = (from, to, share) => from.map((part, at) => part + (to[at] - part) * share);

/** Hills under a low sun, with lines thin enough to show how it was made smaller. */
const hills =
  (sky, ground, ratio = 1.6) =>
  (x, y, across, down) => {
    const sun = Math.hypot((x - 0.7) * ratio, y - 0.32);
    const ridge = 0.58 + 0.08 * Math.sin(x * 9) + 0.03 * Math.sin(x * 31);
    if (y > ridge) return mix(ground, [12, 20, 24], (y - ridge) / (1 - ridge));
    if (sun < 0.09) return [255, 236, 190];
    if (across % 64 === 0 || down % 64 === 0) return mix(sky[0], [255, 255, 255], 0.35);
    return mix(sky[0], sky[1], y / ridge);
  };

const dusk = [
  [44, 58, 110],
  [240, 150, 90],
];
const day = [
  [70, 140, 220],
  [200, 226, 240],
];
const night = [
  [10, 12, 32],
  [70, 60, 120],
];

/** A ring on nothing, through which what lies beneath shows. */
const ring = (x, y) => {
  const away = Math.hypot(x - 0.5, y - 0.5);
  return [90, 200, 160, away > 0.28 && away < 0.44 ? 255 : 0];
};

/** A small face, whose pixels show as squares. */
const face = [
  '................',
  '....yyyyyyyy....',
  '...yyyyyyyyyy...',
  '..yyyyyyyyyyyy..',
  '.yyyyyyyyyyyyyy.',
  '.yyykkyyyykkyyy.',
  '.yyykkyyyykkyyy.',
  '.yyyyyyyyyyyyyy.',
  '.yyyyyyyyyyyyyy.',
  '.yykyyyyyyyykyy.',
  '.yyykyyyyyykyyy.',
  '.yyyykkkkkkyyyy.',
  '..yyyyyyyyyyyy..',
  '...yyyyyyyyyy...',
  '....yyyyyyyy....',
  '................',
];
const inks = { '.': [0, 0, 0, 0], y: [250, 204, 60, 255], k: [40, 30, 20, 255] };

/** Each image by the call that kept it and its place there. */
const images = {
  'lone-0': () => drawn(1440, 900, hills(dusk, [60, 72, 60])),
  'gallery-0': () => drawn(1200, 800, hills(day, [60, 110, 60], 1.5)),
  'gallery-1': () => drawn(600, 1200, hills(night, [30, 40, 70], 0.5)),
  'gallery-2': () => drawn(800, 800, ring),
  'gallery-3': () => drawn(1600, 600, hills(dusk, [90, 60, 40], 2.6)),
  'gallery-4': () => drawn(900, 700, hills(day, [120, 100, 50], 1.3)),
  'icon-0': () => drawn(16, 16, (_, __, x, y) => inks[face[y][x]]),
  'before-0': () => drawn(1000, 700, hills(day, [80, 90, 60], 1.4)),
  'after-0': () => drawn(1000, 700, hills(dusk, [80, 90, 60], 1.4)),
  'pair-0': () => drawn(1000, 700, hills(day, [80, 90, 60], 1.4)),
  'pair-1': () => drawn(1000, 700, hills(dusk, [80, 90, 60], 1.4)),
  ...Object.fromEntries(
    [day, dusk, night, day].map((sky, at) => [
      `four-${at}`,
      () => drawn(960, 600, hills(sky, [40 + at * 30, 90, 60])),
    ]),
  ),
};

/** A workbook of two sheets, the first of them long. */
const regions = ['North', 'South, by the coast', 'East', 'West and the islands', 'Centre'];
const orders = Array.from({ length: 1200 }, (_, at) => [
  String(10_000 + at),
  `2026-${String((at % 12) + 1).padStart(2, '0')}-${String((at % 28) + 1).padStart(2, '0')}`,
  regions[at % regions.length],
  (((at * 7919) % 9973) / 7).toFixed(2),
  at % 9 ? '' : 'Checked by hand, after the count of the second warehouse did not match',
]);
const sheets = [
  { name: 'Orders', rows: [['Order', 'Day', 'Region', 'Amount', 'Note'], ...orders] },
  {
    name: 'By region',
    rows: [['Region', 'Orders'], ...regions.map((region, at) => [region, String(240 - at)])],
  },
];
const table = {
  sheets: sheets.map(({ name, rows }) => ({
    ...{ name, rows: rows.length, columns: rows[0].length },
    ...{ firstRow: 1, firstColumn: 1 },
  })),
  lengths: sheets.map(({ rows }) =>
    rows[0].map((_, column) => Math.max(...rows.map((row) => row[column].length))),
  ),
  rows: sheets.map(({ rows }) => rows),
};

const notes =
  'The window opens in the theme the reader chose, and every size follows the text around it.';

/** Twelve seconds of a quiet note, as WAV. */
function tone() {
  const rate = 8000;
  const samples = Buffer.alloc(rate * 12);
  for (let at = 0; at < samples.length; at++)
    samples[at] = 128 + Math.round(Math.sin((at / rate) * Math.PI * 2 * 220) * 24);
  const head = Buffer.alloc(44);
  head.write('RIFF', 0);
  head.writeUInt32LE(36 + samples.length, 4);
  head.write('WAVEfmt ', 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20);
  head.writeUInt16LE(1, 22);
  head.writeUInt32LE(rate, 24);
  head.writeUInt32LE(rate, 28);
  head.writeUInt16LE(1, 32);
  head.writeUInt16LE(8, 34);
  head.write('data', 36);
  head.writeUInt32LE(samples.length, 40);
  return Buffer.concat([head, samples]);
}

/** Writes them all into `folder`. */
export async function makeShown(folder) {
  await Promise.all([
    ...Object.entries(images).map(([name, make]) => writeFile(join(folder, `${name}.png`), make())),
    writeFile(join(folder, 'table.json'), JSON.stringify(table)),
    writeFile(join(folder, 'notes.md'), notes),
    writeFile(join(folder, 'tone.wav'), tone()),
  ]);
}
