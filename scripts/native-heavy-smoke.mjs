// Opt-in check of the ceiling for heavy work (docs/promises/reservations.md), in the real 2.0 window with
// real agents, on a Windows desktop nobody sees (native-app.mjs). More memory is to stay free than there is, so
// the first chat's build waits until its user has less stay free in Settings. Then there is one place, and four
// chats that build. The scripts of three each start a build, of which their commands say nothing: the second
// waits at its birth, its chat says so and it starts by itself as the first is done, and the last starts at its
// user's word. The command of the third says that it builds, so it waits before it starts at all, and then once.
// All of it runs below the user's own programs, although the program asks for more. A stand-in by the name of a
// build tool computes for a while and notes when it began and ended.
//
//   node scripts/native-heavy-smoke.mjs [--built] [--keep]
//
// It runs five short real Claude replies (Haiku) with the CLI's own login, which CLAUDE_CONFIG_DIR names
// where it is set. All else is the check's own.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import {
  build,
  emptyWorkspace,
  freshHome,
  leaveHome,
  pass,
  stage,
  until,
  windowOf,
  writeWorkspace,
} from './native-app.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const qa = resolve(import.meta.dirname, '../artifacts/native-heavy-qa');
const claude = execFileSync('where.exe', ['claude'], { encoding: 'utf8', windowsHide: true })
  .split(/\r?\n/)
  .find((line) => line.toLowerCase().endsWith('claude.exe'));
assert(claude, 'The Claude CLI is installed.');

if (!process.argv.includes('--built')) build();
const { home, data } = freshHome(qa);
writeWorkspace(data, [], {
  ...emptyWorkspace,
  preferences: {
    lastProvider: 'claude',
    modelByProvider: { claude: 'haiku' },
    reasoningByProvider: {},
  },
});
mkdirSync(join(data, 'reservations'), { recursive: true });
writeFileSync(
  join(data, 'reservations/settings.json'),
  JSON.stringify({ lullMinutes: 3, heavy: 1, freeGb: 4096 }),
);

// A build tool by its name: it asks for the highest priority there is, computes, and notes its times.
const tools = join(qa, 'tools');
mkdirSync(tools, { recursive: true });
const ninja = join(tools, 'ninja.exe');
if (!existsSync(ninja)) {
  const source = join(tools, 'main.rs');
  writeFileSync(
    source,
    `use std::io::Write;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> isize;
    fn GetPriorityClass(process: isize) -> u32;
    fn SetPriorityClass(process: isize, class: u32) -> i32;
}
fn at() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()
}
fn main() {
    let words: Vec<String> = std::env::args().collect();
    let (name, seconds, notes) = (&words[1], words[2].parse().unwrap(), &words[3]);
    let (began, start) = (at(), Instant::now());
    unsafe { SetPriorityClass(GetCurrentProcess(), 0x80) };
    while start.elapsed() < Duration::from_secs(seconds) {
        std::hint::spin_loop();
    }
    let class = unsafe { GetPriorityClass(GetCurrentProcess()) };
    let mut file = std::fs::OpenOptions::new().append(true).create(true).open(notes).unwrap();
    writeln!(file, "{name} {began} {} {class}", at()).unwrap();
}
`,
  );
  execFileSync('rustc', ['-O', '-o', ninja, source], { stdio: 'inherit' });
}
const notes = join(tools, 'notes.txt');
rmSync(notes, { force: true });
/** What the builds that are done noted, by name. */
const noted = () =>
  Object.fromEntries(
    (existsSync(notes) ? readFileSync(notes, 'utf8') : '')
      .split('\n')
      .filter(Boolean)
      .map((line) => line.split(' '))
      .map(([name, began, ended, priority]) => [
        name,
        { began: Number(began), ended: Number(ended), priority: Number(priority) },
      ]),
  );
const forward = (path) => path.replaceAll('\\', '/');
/** A script that builds for so many seconds, as an agent writes one. */
const script = (name, seconds) => {
  const path = join(tools, `${name}.sh`);
  writeFileSync(path, `"${forward(ninja)}" ${name} ${seconds} "${forward(notes)}"\n`);
  return forward(path);
};
const asksFor = (command, word) =>
  `Run the shell command \`${command}\` once with the Bash tool, in the foreground, with a timeout of 600000 milliseconds. ` +
  `Run nothing else. Then answer with exactly the word ${word}.`;
const asks = (name, seconds, word) => asksFor(`bash "${script(name, seconds)}"`, word);

/** The chats as the app saved them, by when they began. */
function saved() {
  for (let left = 100; ; left--) {
    try {
      const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
      const read = ({ file }) => JSON.parse(readFileSync(join(data, 'chats', file), 'utf8'));
      return list.chats.map(read).sort((a, b) => a.createdAt.localeCompare(b.createdAt));
    } catch (error) {
      // Replaced by a save meanwhile: read again a moment later.
      if (!left) throw error;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 20);
    }
  }
}
const last = (chat) => chat?.messages.at(-1);
const runsCommand = (chat) =>
  last(chat)?.blocks.some(({ tool }) => tool?.commandRun && tool.status === 'running');

const { desktop, start, close } = stage(home, {
  PATH: [join(process.env.SystemRoot, 'System32'), process.env.SystemRoot, dirname(claude)].join(
    ';',
  ),
  CLAUDE_CONFIG_DIR: process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude'),
});
try {
  const app = await start();
  const window = windowOf(desktop, app);
  const picture = (name) => window.picture(join(qa, 'pictures', `${name}.png`));
  const reads = async (text) => (await window.parts(/./, text)).some(({ width }) => width);
  const shows = (what, text, timeout) => until(what, () => reads(text), timeout);
  /** A new chat that sends `words`, by its place among them all, once its command runs. */
  const begins = async (words) => {
    const at = saved().length;
    if (at) await window.click('Button', /^New chat/);
    await window.press(await window.find('Edit', 'Message'));
    await window.type(words);
    await window.click('Button', 'Send');
    await until('Its command', () => runsCommand(saved()[at]), 90_000);
    return at;
  };
  const ended = (at) => until('Its answer', () => last(saved()[at]).status !== 'running', 180_000);
  await until('The window', window.shown);
  await window.activate();

  const waiting = /Waiting for its turn/;
  /** How many programs are held, by the file that lets them go on after a crash. */
  const held = () => {
    const file = join(data, 'reservations/frozen.json');
    return existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')).length : 0;
  };
  const kept = await begins(asks('kept', 1, 'Kalimba'));
  await shows('That it waits for memory', /Waiting for free memory/, 30_000);
  await shows('Why', /Less than 4096 GB of memory would stay free for you/);
  await until('Its program held', () => held() === 1);
  await picture('no-memory');
  assert.deepEqual(noted(), {});
  await window.settings('This computer');
  await window.find('Button', /Builds and tests at once/);
  await window.press(await window.reach('Button', /Memory kept free for you/));
  await window.click('RadioButton', 'Nothing');
  await until('It went on', () => noted().kept, 30_000);
  await window.find('Button', /Memory kept free for you.*Nothing/);
  await picture('settings');
  await window.click('TabItem', /^Chats/);
  await ended(kept);
  pass(
    'nothing heavy starts while less memory is free than Settings keeps, and it goes on as that is less',
  );

  const first = await begins(asks('first', 60, 'Marimba'));
  const second = await begins(asks('second', 4, 'Balafon'));
  await shows('That it waits', waiting, 30_000);
  await shows('Why', /One build or test runs at a time/);
  await until('Its program held', () => held() === 1);
  await picture('waits');
  assert(!noted().first && !noted().second, 'neither is done');
  pass('a build that a script starts waits at its birth, and its chat says so');

  await window.click('Button', 'What runs');
  await shows('What has the place', /ninja/);
  await picture('what-runs');
  pass('what has the place is one click away');

  const own = `"${forward(ninja)}" third 4 "${forward(notes)}"`;
  const third = await begins(asksFor(own, 'Celesta'));
  await shows('That it waits', waiting, 30_000);
  assert.equal(held(), 1, 'nothing of it began');
  pass('a command that says it builds waits before it starts');

  const fourth = await begins(asks('fourth', 4, 'Dulcimer'));
  await shows('That it waits', waiting, 30_000);
  await window.click('Button', 'Run it now');
  await until('The fourth build', () => noted().fourth, 30_000);
  assert(!noted().first && !noted().second && !noted().third);
  await picture('run-now');
  pass('at its user’s word one starts beside what runs');

  await until('The third build', () => noted().third, 120_000);
  const { first: one, second: two, third: three, fourth: four } = noted();
  assert(two.began >= one.ended, 'the second began before the first was done');
  assert(two.began - one.ended < 4_000, `it began ${two.began - one.ended} ms after that`);
  assert(three.began >= two.ended, 'the third began before the second was done');
  assert(three.began - two.ended < 8_000, `it began ${three.began - two.ended} ms after that`);
  assert(four.began < one.ended);
  pass(
    `each starts by itself: the second ${two.began - one.ended} ms after the first is done, the third, whose command waited, ${three.began - two.ended} ms after that`,
  );
  // BELOW_NORMAL_PRIORITY_CLASS, though each asked for HIGH_PRIORITY_CLASS.
  assert.deepEqual(
    [one, two, three, four].map(({ priority }) => priority),
    [0x4000, 0x4000, 0x4000, 0x4000],
  );
  pass('each runs below the user’s own programs, whatever it asks for');

  for (const at of [first, second, third, fourth]) {
    await ended(at);
    assert.equal(last(saved()[at]).status, 'complete');
  }
  await until('Nothing waits', async () => !(await reads(waiting)));
  // The time it waited is no time of its command.
  const { slot = 0, commands = 0 } = last(saved()[second]).timeSpent.spent;
  console.log(`note - the second reply was ${slot} ms on hold, and ${commands} ms in commands`);
  assert(slot > 10_000);
  pass('every reply ends with its answer, and the second counts its wait as time on hold');
} finally {
  close();
  await leaveHome(home);
}
