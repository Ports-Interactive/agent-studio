// Fetches the fonts the native window brings (native/fonts), the same families 1.x bundles through
// @fontsource, as the whole variable fonts their authors publish: @fontsource splits each into a
// file per script, which only a browser puts together again.
//
//   node scripts/native-fonts.mjs          Fetch what native/fonts/fonts.json records, checking
//                                          each file's digest.
//   node scripts/native-fonts.mjs --latest Take the newest of each instead, and record it.
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const folder = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'native', 'fonts');
const record = join(folder, 'fonts.json');

/** Each file as it is kept, and where its authors have it. */
const google = (path) => ({ repository: 'google/fonts', path: `ofl/${path}` });
const dyslexic = (path) => ({ repository: 'antijingoist/opendyslexic', path });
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
  'OpenDyslexic-Regular.otf': dyslexic('compiled/OpenDyslexic-Regular.otf'),
  'OpenDyslexic-Italic.otf': dyslexic('compiled/OpenDyslexic-Italic.otf'),
  'OpenDyslexic-Bold.otf': dyslexic('compiled/OpenDyslexic-Bold.otf'),
  'OpenDyslexic-BoldItalic.otf': dyslexic('compiled/OpenDyslexic-Bold-Italic.otf'),
  'OpenDyslexic-OFL.txt': dyslexic('OFL.txt'),
};

const headers = { 'user-agent': 'font-sources' };
async function answer(url) {
  const response = await fetch(url, { headers });
  if (!response.ok) throw new Error(`${url} answered ${response.status}.`);
  return response;
}

const latest = process.argv.includes('--latest');
const known = latest ? undefined : JSON.parse(readFileSync(record, 'utf8'));
const commits = {};
for (const { repository } of Object.values(sources))
  commits[repository] ??=
    known?.commits[repository] ??
    (await (await answer(`https://api.github.com/repos/${repository}/commits/HEAD`)).json()).sha;

mkdirSync(folder, { recursive: true });
const files = Object.fromEntries(
  await Promise.all(
    Object.entries(sources).map(async ([name, { repository, path }]) => {
      const place = path.split('/').map(encodeURIComponent).join('/');
      const url = `https://raw.githubusercontent.com/${repository}/${commits[repository]}/${place}`;
      const bytes = Buffer.from(await (await answer(url)).arrayBuffer());
      const sha256 = createHash('sha256').update(bytes).digest('hex');
      if (known && known.files[name]?.sha256 !== sha256)
        throw new Error(`${name} is not the file native/fonts/fonts.json records.`);
      writeFileSync(join(folder, name), bytes);
      return [name, { repository, path, sha256 }];
    }),
  ),
);
if (latest) writeFileSync(record, `${JSON.stringify({ commits, files }, null, 2)}\n`);
console.log(`${Object.keys(files).length} files in native/fonts`);
