// Fetches the fonts the native window brings (native/fonts), the same families 1.x bundles through
// @fontsource, as the whole variable fonts their authors publish: @fontsource splits each into a
// file per script, which only a browser puts together again. OpenDyslexic is one file there, and its
// later releases set letters further apart: it comes from the package itself.
//
//   node scripts/native-fonts.mjs          Fetch what native/fonts/fonts.json records, checking
//                                          each file's digest.
//   node scripts/native-fonts.mjs --new    Fetch those it lacks as well, and record them.
//   node scripts/native-fonts.mjs --latest Take the newest of each instead, and record it.
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inflateSync } from 'node:zlib';

const folder = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'native', 'fonts');
const record = join(folder, 'fonts.json');

/** Each file as it is kept, and where its authors have it. */
const google = (path) => ({ repository: 'google/fonts', path: `ofl/${path}` });
const dyslexic = (path) => ({ package: '@fontsource/opendyslexic', path });
const face = (style) => dyslexic(`files/opendyslexic-latin-${style}.woff`);
const sources = {
  'Geist.ttf': google('geist/Geist[wght].ttf'),
  'Geist-Italic.ttf': google('geist/Geist-Italic[wght].ttf'),
  'Geist-OFL.txt': google('geist/OFL.txt'),
  'GeistMono.ttf': google('geistmono/GeistMono[wght].ttf'),
  'GeistMono-Italic.ttf': google('geistmono/GeistMono-Italic[wght].ttf'),
  'GeistMono-OFL.txt': google('geistmono/OFL.txt'),
  'Inter.ttf': google('inter/Inter[opsz,wght].ttf'),
  'Inter-Italic.ttf': google('inter/Inter-Italic[opsz,wght].ttf'),
  'Inter-OFL.txt': google('inter/OFL.txt'),
  'AtkinsonHyperlegibleNext.ttf': google(
    'atkinsonhyperlegiblenext/AtkinsonHyperlegibleNext[wght].ttf',
  ),
  'AtkinsonHyperlegibleNext-Italic.ttf': google(
    'atkinsonhyperlegiblenext/AtkinsonHyperlegibleNext-Italic[wght].ttf',
  ),
  'AtkinsonHyperlegibleNext-OFL.txt': google('atkinsonhyperlegiblenext/OFL.txt'),
  'SourceSerif4.ttf': google('sourceserif4/SourceSerif4[opsz,wght].ttf'),
  'SourceSerif4-Italic.ttf': google('sourceserif4/SourceSerif4-Italic[opsz,wght].ttf'),
  'SourceSerif4-OFL.txt': google('sourceserif4/OFL.txt'),
  'JetBrainsMono.ttf': google('jetbrainsmono/JetBrainsMono[wght].ttf'),
  'JetBrainsMono-Italic.ttf': google('jetbrainsmono/JetBrainsMono-Italic[wght].ttf'),
  'JetBrainsMono-OFL.txt': google('jetbrainsmono/OFL.txt'),
  'FiraCode.ttf': google('firacode/FiraCode[wght].ttf'),
  'FiraCode-OFL.txt': google('firacode/OFL.txt'),
  'Saira.ttf': google('saira/Saira[wdth,wght].ttf'),
  'Saira-Italic.ttf': google('saira/Saira-Italic[wdth,wght].ttf'),
  'Saira-OFL.txt': google('saira/OFL.txt'),
  'ChakraPetch-Regular.ttf': google('chakrapetch/ChakraPetch-Regular.ttf'),
  'ChakraPetch-Italic.ttf': google('chakrapetch/ChakraPetch-Italic.ttf'),
  'ChakraPetch-Medium.ttf': google('chakrapetch/ChakraPetch-Medium.ttf'),
  'ChakraPetch-SemiBold.ttf': google('chakrapetch/ChakraPetch-SemiBold.ttf'),
  'ChakraPetch-Bold.ttf': google('chakrapetch/ChakraPetch-Bold.ttf'),
  'ChakraPetch-BoldItalic.ttf': google('chakrapetch/ChakraPetch-BoldItalic.ttf'),
  'ChakraPetch-OFL.txt': google('chakrapetch/OFL.txt'),
  'Quantico-Regular.ttf': google('quantico/Quantico-Regular.ttf'),
  'Quantico-Italic.ttf': google('quantico/Quantico-Italic.ttf'),
  'Quantico-Bold.ttf': google('quantico/Quantico-Bold.ttf'),
  'Quantico-BoldItalic.ttf': google('quantico/Quantico-BoldItalic.ttf'),
  'Quantico-OFL.txt': google('quantico/OFL.txt'),
  'OpenDyslexic-Regular.otf': face('400-normal'),
  'OpenDyslexic-Italic.otf': face('400-italic'),
  'OpenDyslexic-Bold.otf': face('700-normal'),
  'OpenDyslexic-BoldItalic.otf': face('700-italic'),
  'OpenDyslexic-OFL.txt': dyslexic('LICENSE'),
};

/** The font a WOFF file holds: its tables, each compressed by itself, under a directory of their own. */
function unpacked(woff) {
  const count = woff.readUInt16BE(12);
  const tables = Array.from({ length: count }, (_, n) => {
    const at = 44 + n * 20;
    const [from, packed, length] = [4, 8, 12].map((place) => woff.readUInt32BE(at + place));
    const bytes = woff.subarray(from, from + packed);
    return {
      tag: woff.subarray(at, at + 4),
      sum: woff.subarray(at + 16, at + 20),
      data: packed < length ? inflateSync(bytes) : bytes,
    };
  });
  // What a reader that searches the directory by halves starts with.
  const halves = Math.floor(Math.log2(count));
  const directory = Buffer.alloc(12 + count * 16);
  woff.copy(directory, 0, 4, 8);
  const search = [count, 2 ** halves * 16, halves, (count - 2 ** halves) * 16];
  search.forEach((value, at) => directory.writeUInt16BE(value, 4 + at * 2));
  const parts = [directory];
  let end = directory.length;
  for (const [n, { tag, sum, data }] of tables.entries()) {
    const at = 12 + n * 16;
    tag.copy(directory, at);
    sum.copy(directory, at + 4);
    directory.writeUInt32BE(end, at + 8);
    directory.writeUInt32BE(data.length, at + 12);
    // Each begins at a multiple of four bytes.
    const room = Buffer.alloc(Math.ceil(data.length / 4) * 4);
    data.copy(room);
    parts.push(room);
    end += room.length;
  }
  return Buffer.concat(parts);
}

/** A file of a package in node_modules, a font as its own format. */
function packaged(name, path) {
  const bytes = readFileSync(resolve(folder, '../../node_modules', name, path));
  return path.endsWith('.woff') ? unpacked(bytes) : bytes;
}

const headers = { 'user-agent': 'font-sources' };
async function answer(url) {
  const response = await fetch(url, { headers });
  if (!response.ok) throw new Error(`${url} answered ${response.status}.`);
  return response;
}

const latest = process.argv.includes('--latest');
const more = process.argv.includes('--new');
const known = latest ? undefined : JSON.parse(readFileSync(record, 'utf8'));
const commits = {};
for (const { repository } of Object.values(sources))
  if (repository)
    commits[repository] ??=
      known?.commits[repository] ??
      (await (await answer(`https://api.github.com/repos/${repository}/commits/HEAD`)).json()).sha;

mkdirSync(folder, { recursive: true });
const files = Object.fromEntries(
  await Promise.all(
    Object.entries(sources).map(async ([name, source]) => {
      const { repository, path } = source;
      const place = path.split('/').map(encodeURIComponent).join('/');
      const url = `https://raw.githubusercontent.com/${repository}/${commits[repository]}/${place}`;
      const bytes = repository
        ? Buffer.from(await (await answer(url)).arrayBuffer())
        : packaged(source.package, path);
      const sha256 = createHash('sha256').update(bytes).digest('hex');
      const recorded = known?.files[name]?.sha256;
      if (known && (recorded ? recorded !== sha256 : !more))
        throw new Error(`${name} is not the file native/fonts/fonts.json records.`);
      writeFileSync(join(folder, name), bytes);
      return [name, { ...source, sha256 }];
    }),
  ),
);
if (latest || more) writeFileSync(record, `${JSON.stringify({ commits, files }, null, 2)}\n`);
console.log(`${Object.keys(files).length} files in native/fonts`);
