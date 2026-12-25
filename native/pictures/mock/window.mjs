// The native window over the design's sample world, pictured as it stands at places of the design's page, for a look
// beside Edge's picture of the same place (dump.mjs):
//
//   node native/pictures/mock/window.mjs <out folder> [place,…] [look] [width x height]
//
// It runs the `pictures` example as it was built last (cargo build --example pictures --features pictures).
import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import process from 'node:process';

const here = fileURLToPath(new URL('.', import.meta.url));
const world = JSON.parse(readFileSync(join(here, '../workspaces/world.json'), 'utf8'));
const chat = (name) => world.names[name];
/** Where the window opens for a place of the page, and what is done there. */
const PLACES = {
  chat: [chat('tide')],
  history: [chat('tide'), ['click', 'list/history']],
  flows: [chat('tide'), ['click', 'list/flows']],
  screens: [chat('tide'), ['click', 'list/screens']],
  question: [chat('map')],
  plan: [chat('offline')],
  limit: [chat('last')],
  failed: [chat('server')],
  start: [null],
  engine: [null, ['click', 'engine']],
  folder: [null, ['click', 'place/browse']],
  templates: [chat('tide'), ['click', 'plus'], ['click', 'menu/Templates']],
  slash: [chat('forecast'), ['click', 'message'], ['type', '/']],
  plus: [chat('forecast'), ['click', 'plus']],
  branch: [null, ['click', 'start/branch']],
  compare: [null, ['click', 'plus'], ['click', 'menu/Compare models']],
  who: [chat('forecast'), ['click', 'engine']],
  now: ['now'],
  usage: ['usage'],
  settings: ['settings'],
  palette: [chat('tide'), ['key', 'Ctrl+K']],
  menu: [chat('tide'), ['click', 'head/more']],
  ended: [chat('forecast')],
  changes: [chat('tide'), ['click', 'Side panel/Changes']],
  results: [chat('tide'), ['click', 'Side panel/Results']],
  details: [chat('tide'), ['click', 'Side panel/Details']],
  pr: [chat('tide'), ['click', 'pull/209']],
  map: [chat('tide'), ['click', 'Side panel/Changes'], ['click', 'changes/map']],
  time: [chat('tide'), ['click', 'tile/time']],
  context: [chat('tide'), ['click', 'tile/context']],
  limits: [chat('tide'), ['click', 'tile/limits']],
  file: [chat('tide'), ['click', 'Side panel/Changes'], ['click', 'file/src/lib/TideChart.svelte/whole']],
  servers: [chat('tide'), ['click', 'Side panel/Details'], ['click', 'reads/Servers']],
  skills: [chat('tide'), ['click', 'Side panel/Details'], ['click', 'reads/Skills']],
};
const [out, places = 'chat', look, size = '1294x860'] = process.argv.slice(2);
const looks = JSON.parse(readFileSync(join(here, 'looks.json'), 'utf8'));
const own = look ? (looks[look] ?? JSON.parse(look)) : {};
const [width, height] = size.split('x').map(Number);
const named = places === 'all' ? Object.keys(PLACES) : places.split(',');
const { names: _, now, ...workspace } = world;
const shots = named.map((name) => {
  const [place, ...steps] = PLACES[name];
  return { file: name, scene: 'window', size: [width, height], window: [width, height], scale: 1.5, theme: 'dark', look: null, own, steps, workspace, place, now };
});
mkdirSync(out, { recursive: true });
const list = resolve(out, 'shots.json');
writeFileSync(list, JSON.stringify(shots));
const target = process.env.CARGO_TARGET_DIR ?? resolve(here, '../../target');
/** The program as it was built last, wherever Cargo keeps it. */
function program() {
  const found = [];
  const look_ = (folder, deep) => {
    for (const name of readdirSync(folder, { withFileTypes: true })) {
      const path = join(folder, name.name);
      if (name.isDirectory() && deep > 0) look_(path, deep - 1);
      else if (/^pictures(-[0-9a-f]+)?(\.exe)?$/.test(name.name)) found.push([statSync(path).mtimeMs, path]);
    }
  };
  for (const profile of ['debug', 'pictures']) {
    try {
      look_(join(target, profile, 'examples'), 0);
    } catch {
      // That profile was never built.
    }
  }
  found.sort((a, b) => b[0] - a[0]);
  if (!found.length) throw new Error('Build it first: cargo build --example pictures --features pictures');
  return found[0][1];
}
const ran = spawnSync(program(), [list, resolve(out)], { cwd: resolve(here, '../..'), stdio: 'inherit' });
process.exit(ran.status ?? 1);
