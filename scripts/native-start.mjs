// How long the 2.0 app takes to start over real chats: from its process to its window's first frame
// and to the chats in it (native/src/start_times.rs), and the memory it holds once it rests. The app
// runs with a QA identity and a home of its own beside the copy on a Windows desktop nobody sees, over
// files it shares with a copy of an app's chats, of which it gets nothing else: no account, no device,
// no sync. That home goes with the run.
//
//   REAL_CHATS=<copy of the app's data> node scripts/native-start.mjs [--built] [--as <name>]
//
// It starts four times: with nothing kept of the chats, twice with what the first kept
// (light_chats.rs), and once more with their files read from the disk rather than from what Windows
// keeps of them in memory. Numbers count only from a computer with nothing else at work.
import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';
import {
  existsSync,
  linkSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { join, resolve } from 'node:path';
import { hiddenDesktop } from './hidden-desktop.mjs';
import {
  emptyWorkspace,
  environment,
  freshHome,
  identifier,
  leaveHome,
  product,
  running,
  sleep,
  until,
  writeWorkspace,
} from './native-app.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const chats = process.env.REAL_CHATS;
assert(
  chats && existsSync(join(chats, 'workspace.json')),
  "REAL_CHATS names a copy of an app's data",
);
const root = resolve(import.meta.dirname, '..');
const target = process.env.CARGO_TARGET_DIR ?? join(root, 'native/target');
const out = join(root, 'artifacts/native-start');
const args = process.argv.slice(2);
const as = args.includes('--as') ? args[args.indexOf('--as') + 1] : undefined;

if (!args.includes('--built'))
  execFileSync(
    'cargo',
    ['build', '--profile', 'pictures', '--features', 'checks', '--bin', 'agent-studio'],
    {
      cwd: join(root, 'native'),
      stdio: 'inherit',
      env: { ...process.env, TAURI_CONFIG: JSON.stringify({ identifier, productName: product }) },
    },
  );

mkdirSync(out, { recursive: true });
const own = `${resolve(chats)}-start`;
const { home, data } = freshHome(own);
writeWorkspace(data, [], emptyWorkspace);
const saved = JSON.parse(readFileSync(join(chats, 'workspace.json'), 'utf8'));
writeFileSync(
  join(data, 'workspace.json'),
  JSON.stringify({ ...saved, rest: { ...emptyWorkspace, version: saved.rest?.version ?? 3 } }),
);
mkdirSync(join(data, 'chats'), { recursive: true });
for (const name of readdirSync(join(chats, 'chats')))
  linkSync(join(chats, 'chats', name), join(data, 'chats', name));
// What running replies added there, in files the app adds to: they get copies.
if (existsSync(join(chats, 'chat-additions')))
  cpSync(join(chats, 'chat-additions'), join(data, 'chat-additions'), { recursive: true });

const powershell = (script) =>
  execFileSync(
    join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
    ['-NoProfile', '-NonInteractive', '-Command', script],
    { encoding: 'utf8' },
  ).trim();
/** Has Windows let go of what it keeps of these files: opening one past its cache does. */
const forget = (folder) =>
  powershell(
    `Get-ChildItem -LiteralPath '${folder}' -Recurse -File | ForEach-Object { try { ` +
      `[IO.FileStream]::new($_.FullName, 'Open', 'Read', 'ReadWrite, Delete', 4096, ` +
      `[IO.FileOptions]0x20000000).Dispose() } catch {} }`,
  );
const kept = () => {
  const folder = join(data, 'light-chats');
  return existsSync(folder) ? readdirSync(folder).length : 0;
};

const times = join(out, 'times.txt');
const desktop = hiddenDesktop(environment(home, { NATIVE_START_TIMES: times }));
const program = join(target, 'pictures/agent-studio.exe').replaceAll('/', '\\');
const told = [];
let app;
try {
  for (const start of ['nothing kept', 'kept', 'kept again', 'kept, from the disk']) {
    if (start.endsWith('disk')) forget(data);
    rmSync(times, { force: true });
    app = await desktop.start(program, home);
    const said = () => (existsSync(times) ? readFileSync(times, 'utf8') : '');
    await until('the chats', () => said().includes(' the chats\n'), 60_000);
    // What it does once it has them, until nothing more is kept.
    for (let before = -1, now = kept(); before !== now; [before, now] = [now, kept()])
      await sleep(3000);
    const [holds, works] = powershell(
      `$p = Get-Process -Id ${app}; "$($p.PrivateMemorySize64) $($p.CPU)"`,
    ).split(' ');
    const lines = said()
      .trimEnd()
      .split('\n')
      .map((line) => /^(\d+) (.*)/.exec(line));
    told.push({
      start,
      ...Object.fromEntries(lines.map(([, ms, what]) => [what, Number(ms)])),
      MB: Math.round(Number(holds) / 1e6),
      'seconds of work': Math.round(Number(works.replace(',', '.')) * 10) / 10,
      'chats kept': kept(),
    });
    console.log(JSON.stringify(told.at(-1)));
    process.kill(app);
    await until('its end', () => !running(app));
  }
} finally {
  if (app && running(app)) process.kill(app);
  desktop.close();
  await leaveHome(own);
}
if (as) writeFileSync(join(out, `${as}.json`), JSON.stringify(told, null, 1));
