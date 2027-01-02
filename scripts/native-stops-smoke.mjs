// Opt-in check of what stops the chats of a computer (docs/promises/desktop.md), in the
// real 2.0 window with a real agent, on a Windows desktop nobody sees (native-app.mjs): the app is
// ended in the middle of a reply, and the next one has its chat go on from there. Then a command
// waits for a PowerShell that does not start, a program of this check's own by that name, which
// stands still: its chat says so, has it stopped, and the agent, which hears why, goes on without. And a
// restart of the computer waits for a chat that works, whose agent saves where it stands and ends its
// reply, cuts off one whose command hangs, and stops at the dry run every build ends in that is not the
// released app itself.
//
//   node scripts/native-stops-smoke.mjs [--built] [--keep]
//
// It runs some six short real Claude replies (Haiku) with the CLI's own login, which CLAUDE_CONFIG_DIR
// names where it is set. All else is the check's own, and the computer stays on.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import {
  build,
  emptyWorkspace,
  freshHome,
  leaveHome,
  pass,
  running,
  stage,
  until,
  windowOf,
  writeWorkspace,
} from './native-app.mjs';
import { savedChat } from './saved-files.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const qa = resolve(import.meta.dirname, '../artifacts/native-stops-qa');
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

// A PowerShell that never begins, as those of a computer whose Defender crashed: it does nothing at
// all, whatever it is asked. The app asks the very program a chat's command waits for.
const stands = join(qa, 'stands-still');
mkdirSync(stands, { recursive: true });
const powershell = join(stands, 'powershell.exe');
if (!existsSync(powershell)) {
  const source = join(stands, 'main.rs');
  writeFileSync(source, 'fn main() {\n    loop {\n        std::thread::park();\n    }\n}\n');
  execFileSync('rustc', ['-O', '-o', powershell, source], { stdio: 'inherit' });
}

/** Ends what stands still of these, whoever started it: by its own path, since the user's have its name. */
function endStill() {
  const own = powershell.replaceAll("'", "''");
  const ends = `Get-Process powershell | Where-Object Path -eq '${own}' | Stop-Process -Force`;
  execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', ends], {
    stdio: 'ignore',
    windowsHide: true,
  });
}

/** The chats as the app saved them, by when they began. */
function saved() {
  for (let left = 100; ; left--) {
    try {
      const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
      const read = (entry) => savedChat(data, entry);
      return list.chats.map(read).sort((a, b) => a.createdAt.localeCompare(b.createdAt));
    } catch (error) {
      // Replaced by a save meanwhile: read again a moment later.
      if (!left) throw error;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 20);
    }
  }
}
const last = (chat) => chat?.messages.at(-1);
/** Whether the last reply of the chat `at` is over, which nothing tells while a save is under way. */
const isOver = (at) => {
  const reply = last(saved()[at]);
  return reply && reply.status !== 'running';
};
const said = (message) =>
  message.blocks
    .filter((block) => block.type === 'markdown')
    .map((block) => block.text)
    .join('\n');
const runsCommand = (chat, which) =>
  last(chat)?.blocks.some(
    ({ tool }) => tool?.commandRun && tool.status === 'running' && tool.command?.includes(which),
  );

const PINGS = 20;
const ping = (at) => `\`ping -n ${PINGS} 127.0.0.${at}\``;
const works = (word) =>
  `Run these three shell commands one after the other, each in a call of its own, in the foreground: ${ping(1)}, ${ping(2)} and ${ping(3)}. ` +
  `Then answer with exactly the word ${word}.`;
// It is run with Bash, for PowerShell takes a path in quotes for a text. And it asks about PowerShell, since
// the user's own rules may tell of this computer too, and of what helps there.
const hangs = (word) =>
  `Run the shell command \`"${powershell.replaceAll('\\', '/')}" -NoProfile -Command Get-Date\` once with the Bash tool, in the foreground, with a timeout of 600000 milliseconds. ` +
  `If it was stopped or failed, do not run it or anything else again. Then answer with the word ${word}, ` +
  'and after it with what you were told would have PowerShell start again, in a few words, or with NOTHING if nobody told you.';

const { desktop, start, close } = stage(home, {
  PATH: [join(process.env.SystemRoot, 'System32'), process.env.SystemRoot, dirname(claude)].join(
    ';',
  ),
  CLAUDE_CONFIG_DIR: process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude'),
});
try {
  let app = await start();
  let window = windowOf(desktop, app);
  const picture = (name) => window.picture(join(qa, 'pictures', `${name}.png`));
  const reads = async (text) => (await window.parts(/./, text)).some(({ width }) => width);
  const shows = (what, text, timeout) => until(what, () => reads(text), timeout);
  /** A new chat that sends `words`, by its place among them all. */
  const begins = async (words) => {
    const at = saved().length;
    if (at) await window.click('Button', /^New chat/);
    await window.press(await window.find('Edit', 'Message'));
    await window.type(words);
    await window.click('Button', 'Send');
    await until('Its reply', () => last(saved()[at])?.status === 'running', 60_000);
    return at;
  };
  /** The row of a chat in the list, whatever it is called by now and says of it. */
  const row = (at) => {
    const title = saved()[at].title.replace(/[^\w ]/g, '\\$&');
    return new RegExp(`^${title}, `);
  };

  await until('The window', window.shown);
  await window.activate();
  const first = await begins(works('Marimba'));
  await until('Its first command', () => runsCommand(saved()[first], '127.0.0.1'), 90_000);
  // As a crash ends it: nothing is saved of that.
  process.kill(app);
  await until('The end of the app', () => !running(app));
  assert.equal(last(saved()[first]).status, 'running', 'nothing marked it');

  app = await start();
  window = windowOf(desktop, app);
  await until('The window', window.shown);
  await window.activate();
  await until('The mark', () => last(saved()[first]).cutOff);
  assert.equal(last(saved()[first]).cutOff.by, 'app');
  await window.find('Button', /, cut off$/);
  await window.click('Button', row(first));
  await shows('The card', /Cut off as Agent Studio stopped/);
  await shows('What it was at', new RegExp(`ping -n ${PINGS} 127\\.0\\.0\\.1`));
  await picture('cut-off');
  pass('a chat whose app was ended stays in the list, and says at its end what stopped');

  await window.click('Button', 'Continue');
  await until('It goes on', () => saved()[first]?.messages.length === 4, 30_000);
  const [, , after] = saved()[first].messages;
  assert.deepEqual(after.afterStop, { by: 'app' });
  assert.match(said(after), /Agent Studio stopped at .* and has started again since/);
  await shows('That it went on', /Went on after Agent Studio started again/);
  await until('The answer', () => isOver(first), 180_000);
  assert.equal(last(saved()[first]).status, 'complete');
  assert.match(said(last(saved()[first])), /Marimba/);
  await picture('went-on');
  pass('with Continue its agent goes on from there and ends what it was asked');

  // A command that waits for a PowerShell that does not start.
  const waits = await begins(hangs('Tamarind'));
  await until('The command', () => runsCommand(saved()[waits], 'powershell.exe'), 90_000);
  const began = Date.now();
  await shows('That it hangs', /PowerShell does not start/, 120_000);
  const found = Math.round((Date.now() - began) / 1000);
  await window.find('Button', 'Restart…');
  await window.find('Button', /, PowerShell does not start$/);
  await picture('hangs');
  pass(`a command that waits for PowerShell is told of after ${found} seconds`);

  await window.click('Button', 'Stop the command');
  await until('The end of its reply', () => isOver(waits), 90_000);
  assert.equal(last(saved()[waits]).status, 'complete');
  const heard = said(last(saved()[waits]));
  console.log(`note - it answered: ${heard.replace(/\s+/g, ' ').slice(0, 300)}`);
  assert.match(heard, /Tamarind/);
  // Which only the app's own words to its agent say.
  assert.match(heard, /restart|reboot/i);
  assert.doesNotMatch(heard, /NOTHING/);
  await until('The card gone', async () => !(await reads(/This command has waited/)));
  await picture('stopped');
  pass('stopped, it lets its agent go on without');

  // The restart: one that works saves and ends, and one whose command hangs is cut off.
  const saves = await begins(works('Balafon'));
  await until('Its command', () => runsCommand(saved()[saves], '127.0.0.1'), 90_000);
  const cut = await begins(hangs('Zanzibar'));
  await until('The command', () => runsCommand(saved()[cut], 'powershell.exe'), 90_000);
  await window.click('Button', 'Restart…');
  await shows('The dialog', 'Restarting the computer');
  await shows('What cannot hear it', /Cannot hear it: its command hangs/);
  await picture('restart');
  await shows('What saves', /Saves where it stands|, Saved$/, 90_000);
  await picture('restart-saves');
  const dry = join(data, 'restart-dry-run.txt');
  await until('The restart', () => existsSync(dry), 180_000);
  await shows('That it stayed on', /The computer did not restart/, 30_000);
  const [ended, stopped] = [last(saved()[saves]), last(saved()[cut])];
  assert.equal(ended.status, 'complete');
  assert.equal(ended.cutOff?.saved, true, 'its agent ended it for the restart');
  assert.equal(stopped.status, 'cancelled');
  assert.equal(stopped.cutOff?.by, 'computer');
  assert(!stopped.cutOff.saved && stopped.cutOff.asked);
  console.log(`note - it saved: ${said(ended).replace(/\s+/g, ' ').slice(0, 300)}`);
  await window.click('Button', row(saves));
  await shows('Its card', /Ended for the restart/);
  await window.find('Button', 'Continue: All 2 chats');
  await picture('restarted');
  await window.click('Button', row(cut));
  await shows('The other card', /Cut off for the restart/);
  await window.click('Button', row(saves));
  await shows('Its card', /Ended for the restart/);
  pass(
    'a restart has a chat save where it stands and end its reply, and cuts off what cannot hear',
  );

  await window.click('Button', 'Continue');
  await until('It goes on', () => saved()[saves].messages.length === 4, 30_000);
  // It hears the truth: a dry run restarts nothing.
  assert.match(said(saved()[saves].messages[2]), /did not come: it stayed on/);
  await until('The answer', () => isOver(saves), 180_000);
  assert.match(said(last(saved()[saves])), /Balafon/);
  await picture('after');
  pass('after it that chat goes on from where it saved');
} finally {
  close();
  endStill();
  await leaveHome(home);
}
