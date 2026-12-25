// Writes the drawings the window's kit draws with (native/src/kit/{icons,prints}.rs) from the design's
// page (native/pictures/mock/page): each icon as Lucide's lines and redrawn on a grid of 24 by 24 pixels,
// and the models' prints in both ways. Run it after either file of the page changed.
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const page = new URL('../native/pictures/mock/page/', import.meta.url);
const kit = new URL('../native/src/kit/', import.meta.url);
const read = (name, ...of) => new Function(`${readFileSync(new URL(name, page), 'utf8')}; return { ${of.join(', ')} };`)();

/** The squares of a grid of 24 by 24 bits as the path that fills them, those beside one another as one. */
function squares(bits) {
  const raw = Buffer.from(bits, 'base64');
  const on = (x, y) => (raw[(y * 24 + x) >> 3] >> (7 - ((y * 24 + x) & 7))) & 1;
  let path = '';
  for (let y = 0; y < 24; y++)
    for (let x = 0; x < 24; x++)
      if (on(x, y)) {
        let wide = 1;
        while (x + wide < 24 && on(x + wide, y)) wide++;
        path += `M${x} ${y}h${wide}v1h-${wide}z`;
        x += wide;
      }
  return path;
}

const written = (text) => `r#"${text}"#`;
const said = '// Written by scripts/native-kit.mjs from the design\'s page. Do not edit.\n';
const byName = ([one], [other]) => (one < other ? -1 : 1);

const { LINES, DOTS } = read('icons.js', 'LINES', 'DOTS');
const icons = Object.entries(LINES).sort(byName);
for (const name of Object.keys(DOTS)) if (!LINES[name]) throw new Error(`${name} has pixels but no lines`);
writeFileSync(
  new URL('icons.rs', kit),
  `${said}//! Lucide's icons (ISC licence): the insides of their SVG, and the path of the same in pixels.\n
/// By name, each with its lines and, where it was redrawn so, its pixels.
#[rustfmt::skip]
pub const ICONS: [(&str, &str, &str); ${icons.length}] = [
${icons.map(([name, lines]) => `    ("${name}", ${written(lines)}, "${DOTS[name] ? squares(DOTS[name]) : ''}"),`).join('\n')}
];
`,
);

const { PRINTS, PRINT_DOTS } = read('prints.js', 'PRINTS', 'PRINT_DOTS');
const { THEME } = read('theme.js', 'THEME');
const colors = (name) => [0, 1, 2, 3, 4].map((at) => `"${THEME.art[`--art-${name}-${at}`] ?? 'transparent'}"`).join(', ');
const SIZES = [10, 15, 21, 24];
const prints = Object.entries(PRINTS).sort(byName);
writeFileSync(
  new URL('prints.rs', kit),
  `${said}//! The models' prints: the insides of their SVG on 64 units, and in pixels on ${SIZES.join(', ')}.\n
pub const SIZES: [u32; ${SIZES.length}] = [${SIZES.join(', ')}];

/// By model, each with its colors, its shapes and its pixels at each size.
#[rustfmt::skip]
pub const PRINTS: [(&str, [&str; 5], &str, [&str; ${SIZES.length}]); ${prints.length}] = [
${prints.map(([name, shapes]) => `    ("${name}", [${colors(name)}], ${written(shapes)}, [${SIZES.map((size) => written(PRINT_DOTS[name]?.[size] ?? '')).join(', ')}]),`).join('\n')}
];
`,
);
console.log(`${icons.length} icons, ${prints.length} prints in ${fileURLToPath(kit)}`);
