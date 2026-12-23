// One picture of a shot's three, 1.x's, the native one and their difference, stacked and cropped:
//   node native/pictures/sheet.mjs <file> [x y width height] [times]
import { readFile, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { readPng, writePng } from './png.mjs';

const out = resolve(
  fileURLToPath(new URL('.', import.meta.url)),
  '../../artifacts/native-pictures',
);
const [file, ...numbers] = process.argv.slice(2);
const sides = ['page', 'native', 'difference'];
const pictures = await Promise.all(
  sides.map(async (side) => readPng(await readFile(join(out, side, `${file}.png`)))),
);
const shots = JSON.parse(await readFile(join(out, 'results.json'), 'utf8'));
const { scale } = shots.find((shot) => shot.file === file);
const [x, y, width, height] =
  numbers.length >= 4
    ? numbers.slice(0, 4).map((value) => Math.round(value * scale))
    : [0, 0, pictures[0].width, pictures[0].height];
const times = Number(numbers[4] ?? 1);
const gap = 6;
const sheet = {
  width: width * times,
  height: (height * times + gap) * 3 - gap,
  data: Buffer.alloc(width * times * ((height * times + gap) * 3 - gap) * 4, 128),
};
for (const [at, picture] of pictures.entries())
  for (let row = 0; row < height * times; row++)
    for (let column = 0; column < width * times; column++) {
      const from =
        ((y + Math.floor(row / times)) * picture.width + x + Math.floor(column / times)) * 4;
      const to = ((at * (height * times + gap) + row) * sheet.width + column) * 4;
      picture.data.copy(sheet.data, to, from, from + 4);
    }
await writeFile(join(out, 'sheet.png'), writePng(sheet));
console.log(join(out, 'sheet.png'));
