// Regenerates every app icon from the mark, Wing: the SVG sources in static/, web and PWA PNGs, and
// the Tauri icon set (with Windows icons drawn for their sizes).
// Usage from the repository root: node scripts/brand-icons.mjs
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { chromium } from '@playwright/test';

const ink = '#ededf0';
const accent = '#7cdd93';

// The mark on a 64-unit grid, a kite over two wings that read as an A, and how much of a tile of 512
// it takes. Smaller icons have wider gaps and heavier wings, so that the three stay apart at 16px too.
// The page and 2.0's window draw it by the same file.
const marks = JSON.parse(readFileSync('src/lib/brand-marks.json', 'utf8'));
const sized = (size) =>
  size < 24 ? 'tiny' : size < 36 ? 'small' : size < 48 ? 'medium' : 'regular';

const defs = `<defs><linearGradient id="tile" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#202025"/><stop offset="1" stop-color="#0c0c0e"/></linearGradient><radialGradient id="glow" cx="0.5" cy="0.3" r="0.75"><stop offset="0" stop-color="${accent}" stop-opacity="0.13"/><stop offset="1" stop-color="${accent}" stop-opacity="0"/></radialGradient></defs>`;

// A rounded tile for desktop icons and favicons, or a full-bleed square that phones round
// themselves. One that a launcher may cut to a circle has the mark within that (`span`).
function icon({ mark = 'regular', rounded = true, span = marks[mark].span } = {}) {
  const radius = rounded ? 116 : 0;
  const offset = (512 - span) / 2;
  const { kite, wings } = marks[mark];
  const edge = rounded
    ? '<rect x="2" y="2" width="508" height="508" rx="114" fill="none" stroke="#ffffff" stroke-opacity="0.09" stroke-width="4"/>'
    : '';
  return `<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">${defs}<rect width="512" height="512" rx="${radius}" fill="url(#tile)"/><rect width="512" height="512" rx="${radius}" fill="url(#glow)"/>${edge}<g transform="translate(${offset} ${offset}) scale(${span / 64})"><path d="${kite}" fill="${accent}"/><path d="${wings}" fill="${ink}"/></g></svg>\n`;
}

// An ICO file with PNG entries, in the order Tauri writes them.
function ico(entries) {
  const header = Buffer.alloc(6 + entries.length * 16);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(entries.length, 4);
  let offset = header.length;
  entries.forEach(({ size, png }, index) => {
    const at = 6 + index * 16;
    header.writeUInt8(size >= 256 ? 0 : size, at);
    header.writeUInt8(size >= 256 ? 0 : size, at + 1);
    header.writeUInt16LE(1, at + 4);
    header.writeUInt16LE(32, at + 6);
    header.writeUInt32LE(png.length, at + 8);
    header.writeUInt32LE(offset, at + 12);
    offset += png.length;
  });
  return Buffer.concat([header, ...entries.map(({ png }) => png)]);
}

// An ICNS file without its pictures below 128 pixels. macOS 26 does not know the shape of those for its
// own and sets them on a grey tile. Without them it draws each size from the larger ones, shaped as they are.
function large(icns) {
  const small = new Set(['is32', 's8mk', 'il32', 'l8mk', 'ic11', 'ic12']);
  const kept = [];
  for (let at = 8; at < icns.length; at += icns.readUInt32BE(at + 4))
    if (!small.has(icns.toString('latin1', at, at + 4)))
      kept.push(icns.subarray(at, at + icns.readUInt32BE(at + 4)));
  const header = Buffer.from('icns\0\0\0\0', 'latin1');
  header.writeUInt32BE(
    kept.reduce((length, one) => length + one.length, header.length),
    4,
  );
  return Buffer.concat([header, ...kept]);
}

writeFileSync('static/agent-studio.svg', icon());
writeFileSync('static/favicon.svg', icon({ mark: 'small' }));

// The graphics card would draw every edge in a few steps alone.
const args = ['--disable-gpu', '--force-color-profile=srgb'];
const browser = await chromium.launch({ channel: 'msedge', args });
const page = await browser.newPage({ deviceScaleFactor: 1 });
async function render(svg, size) {
  await page.setViewportSize({ width: size, height: size });
  await page.setContent(
    `<!doctype html><body style="margin:0;background:transparent">${svg.replace('width="512" height="512"', `width="${size}" height="${size}"`)}</body>`,
  );
  return page.screenshot({
    omitBackground: true,
    clip: { x: 0, y: 0, width: size, height: size },
  });
}

writeFileSync('static/favicon.png', await render(icon({ mark: 'small' }), 128));
for (const [file, size, span] of [
  ['static/icons/icon-192.png', 192],
  ['static/icons/icon-512.png', 512],
  ['static/icons/icon-512-maskable.png', 512, 288],
  ['static/icons/apple-touch-icon.png', 180],
])
  writeFileSync(file, await render(icon({ rounded: false, span }), size));

const master = 'artifacts/brand/master-1024.png';
mkdirSync('artifacts/brand', { recursive: true });
writeFileSync(master, await render(icon(), 1024));
// Windows shows a window's icon at 16 and in its taskbar at 24, each times the display's scale.
const entries = [];
for (const size of [32, 16, 20, 24, 30, 36, 40, 48, 64, 256])
  entries.push({ size, png: await render(icon({ mark: sized(size) }), size) });
const windowsIcon = ico(entries);
const small32 = entries[0].png;
await browser.close();

// Tauri writes the desktop, Windows Store, macOS, iOS and Android icons from the
// master; the small Windows sizes then use the tuned variants.
execFileSync(
  process.execPath,
  ['node_modules/@tauri-apps/cli/tauri.js', 'icon', master, '--ios-color', '#0c0c0e'],
  { stdio: 'inherit' },
);
writeFileSync('src-tauri/icons/icon.icns', large(readFileSync('src-tauri/icons/icon.icns')));
writeFileSync('src-tauri/icons/icon.ico', windowsIcon);
writeFileSync('src-tauri/icons/32x32.png', small32);
console.log('Brand icons regenerated.');
