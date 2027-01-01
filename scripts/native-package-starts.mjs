// Starts the Mac's package of 2.0 as whoever downloaded it does: sealed and hardened as it is, by the
// Finder's own way, each of its two halves, in a home of its own. It started where its window is on the
// screen and it runs on ten seconds later. The release workflow asks for that before the package joins a
// beta, since one that did not start could not even update itself again.
//
//   node scripts/native-package-starts.mjs <folder with the .app.tar.gz> <folder for the pictures>
//
// A Mac with Apple's processor runs the half for Intel by Rosetta. On somebody's own Mac give the package an
// identity of its own (`--config` of native-package.mjs).
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  realpathSync,
  rmSync,
  statSync,
} from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const OURS = 'com.vinicius.agentstudio';
/** What `ps` says of a process that Rosetta runs (`P_TRANSLATED`). */
const TRANSLATED = 0x20000;
/** How long the window may take to come: GitHub's Macs are slow, and Rosetta translates the program first. */
const COMES = 120_000;

/** The windows on the screen, as macOS tells everyone: whose, where, and on which layer. */
const WINDOWS = `ObjC.import('CoreGraphics');
  const all = $.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, $.kCGNullWindowID);
  JSON.stringify(ObjC.deepUnwrap(ObjC.castRefToObject(all)))`;

const run = (program, ...args) => execFileSync(program, args, { encoding: 'utf8' }).trim();
/** Pictures the screen, on a Mac of GitHub's: on somebody's own it shows what is theirs, and macOS asks them first. */
const pictured = (path) => process.env.CI && run('screencapture', '-x', path);
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

async function until(what, check) {
  const deadline = Date.now() + COMES;
  for (;;) {
    const value = check();
    if (value) return value;
    assert(Date.now() < deadline, `${what} never came`);
    await sleep(500);
  }
}

/** The process of the app that lies at `app`, by its own program. */
function running(app) {
  const all = run('ps', '-axo', 'pid=,comm=').split('\n');
  const parts = all.map((line) => /^\s*(\d+)\s+(.*)$/.exec(line));
  const found = parts.find((part) => part?.[2].startsWith(`${app}/Contents/MacOS/`));
  return found && Number(found[1]);
}

/** Opens the half of `app` for the processors `half`, looks at its window and ends it. */
async function starts(app, half, home, picture) {
  const began = Date.now();
  run('open', '-n', '--arch', half, '--env', `HOME=${home}`, app);
  const id = await until(`The app for ${half}`, () => running(app));
  try {
    const window = () => {
      assert.equal(running(app), id, `the app for ${half} ended`);
      const all = JSON.parse(run('osascript', '-l', 'JavaScript', '-e', WINDOWS));
      const own = all.filter((one) => one.kCGWindowOwnerPID === id && one.kCGWindowLayer === 0);
      return own.map((one) => one.kCGWindowBounds).find(({ Width }) => Width > 400);
    };
    const { Width, Height } = await until(`The window of the app for ${half}`, window);
    const took = Date.now() - began;
    const flags = Number.parseInt(run('ps', '-o', 'flags=', '-p', String(id)), 16);
    const translated = process.arch === 'arm64' && half === 'x86_64';
    assert.equal((flags & TRANSLATED) !== 0, translated, `another half than that for ${half} runs`);
    await sleep(10_000);
    assert(window(), `the window of the app for ${half} is gone`);
    pictured(picture);
    console.log(
      `ok - the app for ${half} shows its window, ${Width} by ${Height}, ${took} ms after it was opened, and runs on`,
    );
  } finally {
    if (running(app)) process.kill(id);
    await until('The end of the app', () => !running(app));
  }
}

const [from, pictures] = process.argv.slice(2).map((path) => resolve(path));
if (!pictures) throw new Error('Name the folder of the package, and one for the pictures.');
mkdirSync(pictures, { recursive: true });
const files = readdirSync(from, { recursive: true }).map(String);
const archives = files.filter((path) => path.endsWith('.app.tar.gz'));
assert.equal(archives.length, 1, `There are ${archives.length} packages in ${from}.`);
const folder = realpathSync(mkdtempSync(join(tmpdir(), 'agent-studio-starts-')));
const began = Date.now();
try {
  run('tar', '-xzf', join(from, archives[0]), '-C', folder);
  const app = join(
    folder,
    readdirSync(folder).find((name) => name.endsWith('.app')),
  );
  run('codesign', '--verify', '--deep', '--strict', app);
  const told = (key) =>
    run('plutil', '-extract', key, 'raw', '-o', '-', join(app, 'Contents/Info.plist'));
  assert(
    process.env.CI || told('CFBundleIdentifier') !== OURS,
    'It would start beside the app of whoever sits here: give the package an identity of its own.',
  );
  const program = join(app, 'Contents/MacOS', told('CFBundleExecutable'));
  const halves = run('lipo', '-archs', program).split(' ');
  assert.deepEqual(halves.toSorted(), ['arm64', 'x86_64'], 'It is not for both kinds of Mac.');
  for (const half of halves.filter((half) => process.arch === 'arm64' || half === 'x86_64')) {
    const home = join(folder, half);
    mkdirSync(home);
    await starts(app, half, home, join(pictures, `${half}.png`));
  }
} catch (error) {
  // What macOS wrote down of an app that ended by itself, which takes it a moment.
  await sleep(10_000);
  const reports = join(homedir(), 'Library/Logs/DiagnosticReports');
  for (const name of existsSync(reports) ? readdirSync(reports) : [])
    if (/^agent-studio.*\.(ips|crash)$/.test(name) && statSync(join(reports, name)).mtimeMs > began)
      copyFileSync(join(reports, name), join(pictures, name));
  pictured(join(pictures, 'failed.png'));
  throw error;
} finally {
  rmSync(folder, { recursive: true, force: true });
}
