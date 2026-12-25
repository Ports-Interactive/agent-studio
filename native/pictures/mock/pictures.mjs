// Sets the window's picture of a place beside Edge's and tells where they differ, tile by tile:
//
//   node native/pictures/mock/pictures.mjs <folder> [place,…|all] [--tile 48] [--most 12] [--save]
//
// With --save it writes <place>.differs.png: Edge's picture, the window's and what differs in red.
import { readdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import process from 'node:process';
import { readPng, writePng } from '../png.mjs';

const args = process.argv.slice(2);
const option = (name, otherwise) => {
  const at = args.indexOf(`--${name}`);
  return at < 0 ? otherwise : Number(args.splice(at, 2)[1]);
};
const flag = (name) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 && !!args.splice(at, 1);
};
const tile = option('tile', 48), most = option('most', 12), by = option('by', 40), save = flag('save');
const [folder, only = 'all'] = args;
const files = (await readdir(folder)).filter((name) => name.endsWith('.native.png')).map((name) => name.slice(0, -11));
const places = only === 'all' ? files : only.split(',');

const raw = async (file) => readPng(await readFile(file));
const all = [];
for (const place of places) {
  const [page, own] = await Promise.all([raw(join(folder, `${place}.page.png`)), raw(join(folder, `${place}.native.png`))]);
  const [width, height] = [Math.min(page.width, own.width), Math.min(page.height, own.height)];
  const across = Math.ceil(width / tile), tiles = new Float64Array(across * Math.ceil(height / tile));
  const red = save ? Buffer.alloc(width * height * 3) : null;
  let off = 0;
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const a = (y * page.width + x) * 4, b = (y * own.width + x) * 4;
      const d = Math.max(Math.abs(page.data[a] - own.data[b]), Math.abs(page.data[a + 1] - own.data[b + 1]), Math.abs(page.data[a + 2] - own.data[b + 2]));
      if (red) {
        const at = (y * width + x) * 3, v = Math.min(255, d * 3);
        red[at] = v;
        red[at + 1] = red[at + 2] = d > by ? 0 : Math.min(40, d);
      }
      if (d <= by) continue;
      off++;
      tiles[Math.floor(y / tile) * across + Math.floor(x / tile)] += d;
    }
  const share = (100 * off) / (width * height);
  all.push([place, share]);
  const worst = [...tiles].map((v, i) => [v, i]).sort((a, b) => b[0] - a[0]).slice(0, most).filter(([v]) => v > 1500);
  console.log(`${place}: ${share.toFixed(2)}% of the pixels differ by more than ${by}`);
  if (places.length < 6) for (const [v, i] of worst) console.log(`   at ${((i % across) * tile) / 1.5} ${(Math.floor(i / across) * tile) / 1.5}  ${Math.round(v)}`);
  if (save) {
    // Edge's, the window's and what differs, one above another.
    const data = Buffer.alloc(width * height * 3 * 4, 255);
    for (let y = 0; y < height; y++)
      for (let x = 0; x < width; x++) {
        const to = (y * width + x) * 4, next = width * height * 4;
        page.data.copy(data, to, (y * page.width + x) * 4, (y * page.width + x) * 4 + 3);
        own.data.copy(data, to + next, (y * own.width + x) * 4, (y * own.width + x) * 4 + 3);
        red.copy(data, to + next * 2, (y * width + x) * 3, (y * width + x) * 3 + 3);
      }
    await writeFile(join(folder, `${place}.differs.png`), writePng({ width, height: height * 3, data }));
  }
}
if (places.length > 1) console.log(`on average ${(all.reduce((sum, [, v]) => sum + v, 0) / all.length).toFixed(2)}%`);
