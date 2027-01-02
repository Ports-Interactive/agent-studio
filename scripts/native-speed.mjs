// What the 2.0 window costs over real chats (native/pictures/window/speed): the real shell in a
// window that fills a 4K display, on a Windows desktop nobody sees, over a copy of an app's data,
// with what a user does sent as the system sends it. It tells how often the window kept the pace of
// the display, what its frames took and how much of a core it all was, and with --profile where the
// window's thread spent that time. It prints no text of a chat.
//
//   REAL_CHATS=<copy of the app's data> node scripts/native-speed.mjs [part …]
//     [--profile [--seconds 6]] [--built] [--scale 1.5] [--as <name>] [--again] [--keep] [--heap]
//   node scripts/native-speed.mjs --pages <workspace> [part …]
//
// --pages goes through the pages and the windows over them instead, and from one place to the next. Its
// workspace is a name in native/pictures/workspaces, as `full`, or the folder of an app's data, whose
// fleet it takes with what its accounts last reported and without its chats. No account is asked.
// --heap writes who holds the memory of the heap after each part to <part>.heap, in kilobytes, which
// native-profile.mjs reads as it does the stacks of --profile. It slows what it watches.
// --again starts over the folder a run with --keep left, as a second start of the app does:
// `start kept --keep` first, which waits until what the chats were lightened to is kept, then
// `start --again`.
//
// The copy stays as it is: the app works on a folder of its own beside it that shares its files, and
// goes with the run unless it is to be kept. Numbers count only from a computer with nothing else at
// work.
import { execFileSync, spawnSync } from 'node:child_process';
import assert from 'node:assert/strict';
import {
  copyFileSync,
  cpSync,
  existsSync,
  linkSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { join, resolve } from 'node:path';
import { hiddenDesktop } from './hidden-desktop.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const root = resolve(import.meta.dirname, '..');
const target = process.env.CARGO_TARGET_DIR ?? join(root, 'native/target');
const out = join(root, 'artifacts/native-speed');
const args = process.argv.slice(2);
const option = (name) => {
  const at = args.indexOf(name);
  return at < 0 ? undefined : args.splice(at, 2)[1];
};
const flag = (name) => {
  const at = args.indexOf(name);
  return at >= 0 && args.splice(at, 1).length > 0;
};
const [scale, as] = [option('--scale') ?? '1.5', option('--as')];
/** For how many seconds of each part --profile looks. */
const sampled = option('--seconds') ?? '6';
const [built, profile, again] = [flag('--built'), flag('--profile'), flag('--again')];
const [heap, keep] = [flag('--heap'), flag('--keep')];
const pages = option('--pages');
const chats = process.env.REAL_CHATS;
assert(
  pages || (chats && existsSync(join(chats, 'workspace.json'))),
  "REAL_CHATS names a copy of an app's data",
);
/** How long one part may take, in milliseconds. */
const LONGEST = 120_000;

if (!built)
  execFileSync('cargo', ['build', '--profile', 'pictures', '--features', 'speed', '--bins'], {
    cwd: join(root, 'native'),
    stdio: 'inherit',
  });

/** A folder that shares every file of the copy: what the app saves goes into files of its own. */
function shared() {
  const data = `${resolve(chats)}-speed`;
  if (again) return data;
  rmSync(data, { recursive: true, force: true });
  mkdirSync(join(data, 'chats'), { recursive: true });
  for (const name of readdirSync(chats))
    if (statSync(join(chats, name)).isFile()) copyFileSync(join(chats, name), join(data, name));
  for (const name of readdirSync(join(chats, 'chats'))) {
    const [from, to] = [chats, data].map((folder) => join(folder, 'chats', name));
    linkSync(from, to);
  }
  // What running replies added there stands in files the app adds to, so those are copied.
  for (const folder of ['chat-additions', 'workflows'])
    if (existsSync(join(chats, folder)))
      cpSync(join(chats, folder), join(data, folder), { recursive: true });
  return data;
}

/** Removes the folder of an app that ended, which holds its files a moment longer. */
async function gone(data) {
  for (let turn = 0; turn < 40; turn++)
    try {
      return rmSync(data, { recursive: true, force: true });
    } catch {
      await new Promise((next) => setTimeout(next, 250));
    }
  console.log(`note - something still holds ${data}`);
}

/** The workspace the pages stand over, which stays in the folder of what this check writes. */
function fleet() {
  const known = join(root, 'native/pictures/workspaces', `${pages}.json`);
  if (existsSync(known)) return known;
  const read = (name) => JSON.parse(readFileSync(join(pages, name), 'utf8'));
  const [{ rest }, installation] = [read('workspace.json'), read('installation.json')];
  const device = read('device-settings.json').values;
  const { connections, accounts, environments } = rest.fleet;
  const kept = JSON.parse(device['agent-studio.usage-readings']).readings;
  const readings = Object.values(kept).filter((reading) => reading.connectionId);
  const own = (id) => {
    const place = environments.find((place) => place.id === id);
    return place.id === installation.id || place.discoveredOn === installation.id;
  };
  const provider = (id) => accounts.find((account) => account.id === id).provider;
  const ready = (id) => ({ id, installed: true, version: '2.1.400', auth: 'ready', detail: '' });
  const inventory = ['claude', 'codex', 'gemini'].map((id) => ({
    id,
    path: `C:\\CLIs\\${id}.exe`,
  }));
  const full = JSON.parse(readFileSync(join(root, 'native/pictures/workspaces/full.json'), 'utf8'));
  const workspace = {
    ...rest,
    installation,
    device,
    conversations: [],
    answers: full.answers,
    accounts: {
      clis: ['claude', 'codex', 'gemini'].map(ready),
      statuses: Object.fromEntries(
        connections
          .filter((one) => own(one.environmentId))
          .map((one) => [one.id, ready(provider(one.accountId))]),
      ),
      inventories: Object.fromEntries(
        environments.filter((place) => own(place.id)).map((place) => [place.id, inventory]),
      ),
      usage: Object.fromEntries(readings.map((reading) => [reading.connectionId, reading])),
    },
  };
  const file = join(out, 'fleet.json');
  writeFileSync(file, JSON.stringify(workspace));
  return file;
}

const data = pages ? undefined : shared();
const log = join(out, 'window.log');
mkdirSync(out, { recursive: true });
rmSync(log, { force: true });
for (const name of readdirSync(out)) if (name.endsWith('.heap')) rmSync(join(out, name));
const desktop = hiddenDesktop({
  ...process.env,
  ...(pages ? { PAGES: fleet() } : { REAL_CHATS: data }),
  ...(heap ? { NATIVE_HEAP: '1' } : {}),
});
const said = () => (existsSync(log) ? readFileSync(log, 'utf8').trimEnd().split('\n') : []);
const sampler = join(target, 'pictures/native-sampler.exe');
try {
  const program = join(target, 'pictures/native-checks.exe').replaceAll('/', '\\');
  const given = [out, scale, 'speed', ...args];
  const id = await desktop.start(program, join(root, 'native'), given);
  const runs = () => {
    try {
      return process.kill(id, 0);
    } catch {
      return false;
    }
  };
  let [read, moved] = [0, Date.now()];
  while (runs() && Date.now() - moved < LONGEST) {
    const lines = said();
    for (const line of lines.slice(read)) {
      moved = Date.now();
      const part = /^begins (.*)/.exec(line)?.[1];
      if (part && profile) {
        const file = join(out, `${part}.stacks`);
        spawnSync(sampler, [String(id), sampled, file], { stdio: 'inherit' });
      }
      const held = /^held (.*)/.exec(line)?.[1];
      if (held) {
        const files = ['held', 'heap'].map((kind) => join(out, `${held}.${kind}`));
        spawnSync(sampler, [String(id), ...files], { stdio: 'inherit' });
      } else if (!part) console.log(line);
    }
    read = Math.max(read, lines.length);
    await new Promise((next) => setTimeout(next, 50));
  }
  for (const line of said().slice(read)) if (!line.startsWith('begins ')) console.log(line);
  if (runs()) process.kill(id);
} finally {
  desktop.close();
  if (data && !keep) await gone(data);
}
const lines = said();
if (as)
  writeFileSync(
    join(out, `${as}.json`),
    JSON.stringify(
      lines.filter((line) => line.startsWith('{')).map((line) => JSON.parse(line)),
      null,
      1,
    ),
  );
assert.equal(lines.at(-1), 'all went well', 'something did not go well');
