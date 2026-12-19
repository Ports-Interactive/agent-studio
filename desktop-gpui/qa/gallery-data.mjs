// Compact synthetic PNGs with distinctive shapes, colours and dimensions.
// The CLI reads them through send_files, which retains the original bytes.
import { crc32, deflateSync } from 'node:zlib';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

function number(n) {
  const out = Buffer.alloc(4);
  out.writeUInt32BE(n);
  return out;
}
function chunk(name, bytes) {
  const data = Buffer.concat([Buffer.from(name), bytes]);
  return Buffer.concat([number(bytes.length), data, number(crc32(data))]);
}

const colors = [
  [0x8986c5, 0xffdcad, 0x69679d, 0x494578, 0x242444],
  [0xef9469, 0xfce7b2, 0xc76947, 0x963e34, 0x572638],
  [0x70b8b1, 0xe2f1ae, 0x399996, 0x277575, 0x153d4a],
  [0xf3c384, 0xfff4cf, 0xd99560, 0xa56957, 0x5b3841],
  [0x799acc, 0xbfe4f1, 0x5280b2, 0x476895, 0x203854],
];
const sizes = [
  [360, 240],
  [250, 286],
  [396, 240],
  [270, 360],
  [320, 320],
  [480, 194],
  [280, 222],
  [420, 240],
];

function landscape(i, width, height) {
  const palette = colors[i % colors.length];
  const data = Buffer.alloc((3 * width + 1) * height);
  let offset = 0;
  for (let y = 0; y < height; y++) {
    offset++;
    for (let x = 0; x < width; x++) {
      const u = x / width,
        v = y / height;
      const a = u * 6 + i;
      const sun = Math.hypot(((u - 0.25 - 0.12 * (i % 5)) * width) / height, v - 0.32) < 0.132;
      const band =
        v > 0.89 + 0.09 * Math.sin(a)
          ? 4
          : v > 0.69 + 0.16 * Math.cos(a + 1)
            ? 3
            : v > 0.46 + 0.14 * Math.sin(1.6 * a) - 0.05 * Math.sin(4 * a)
              ? 2
              : sun
                ? 1
                : 0;
      data.writeUIntBE(palette[band], offset, 3);
      offset += 3;
    }
  }
  return Buffer.concat([
    Buffer.from('89504e470d0a1a0a', 'hex'),
    chunk('IHDR', Buffer.concat([number(width), number(height), Buffer.from([8, 2, 0, 0, 0])])),
    chunk('IDAT', deflateSync(data)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

export function scenery(dir, count = 48) {
  mkdirSync(dir, { recursive: true });
  return Array.from({ length: count }, (_, i) => {
    const [width, height] = sizes[i % sizes.length];
    const name = 'View ' + String(i).padStart(2, '0') + '.png';
    const bytes = landscape(i, width, height);
    writeFileSync(join(dir, name), bytes);
    return { name, width, height, bytes: bytes.length };
  });
}
