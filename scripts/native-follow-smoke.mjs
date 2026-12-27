// Opt-in check of the 2.0 window with a real agent: as a reply ends its work folds to a line and its
// answer, longer than the window, shows from where it begins (asked for on 2026-12-27: "instead of
// scrolling to the bottom of the agent reply, scroll it to the top"), and a chat follows its end while
// its reply works step after step, also for whoever clicks in it meanwhile, on its words and beside them
// (reported 2026-12-26: "everytime I click anywhere on the chat it stop automatically scrolling even
// though I'm still "full scrolled" at the bottom"). Turned up, the wheel has it stay, and the way back
// leads to its end. In a QA build on a Windows desktop nobody sees (native-app.mjs).
//
//   node scripts/native-follow-smoke.mjs [--built] [--keep]
//
// It runs two real Claude replies (Haiku: three commands and a list longer than the window, then ten
// short `ping`s one after another) with the CLI's own login, which CLAUDE_CONFIG_DIR names where it is
// set, as native-reply-smoke.mjs does. All else is its own.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import {
  build,
  emptyWorkspace,
  freshHome,
  leaveHome,
  pass,
  sleep,
  stage,
  until,
  windowOf,
  writeWorkspace,
} from './native-app.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const qa = resolve(import.meta.dirname, '../artifacts/native-follow-qa');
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

/** The last message of the one chat, as the app saved it. */
function reply() {
  try {
    const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
    const chat = readFileSync(join(data, 'chats', list.chats[0].file), 'utf8');
    return JSON.parse(chat).messages.at(-1);
  } catch {
    // Not there yet, or replaced by a save meanwhile.
    return undefined;
  }
}

let before;
/** Does `meanwhile` again and again while the reply runs, and answers with it as it ended. */
async function whileItRuns(meanwhile) {
  for (;;) {
    const last = reply();
    // One that cannot be read at the moment runs on.
    if (last && last.status !== 'running') {
      assert.equal(last.status, 'complete', last.error);
      before = last.id;
      return last;
    }
    await meanwhile();
  }
}

// Longer than the window, so that whatever comes after it moves the chat.
const fills =
  'Run the shell command `ping -n 2 127.0.0.1` three times one after another, each in a call of its ' +
  'own that you wait for before you go on. Then write the numbers from 1 to 70, each as a list item ' +
  'of its own, and nothing else.';
const works =
  'Run the shell command `ping -n 3 127.0.0.1` ten times one after another, each in a call of its ' +
  'own that you wait for before you go on. Right before each write one short sentence of its own ' +
  'that begins with "Next comes number" and its number, from 1 to 10. Then answer with exactly ' +
  'the word Marimba.';
const { desktop, start, close } = stage(home, {
  PATH: [join(process.env.SystemRoot, 'System32'), process.env.SystemRoot, dirname(claude)].join(
    ';',
  ),
  CLAUDE_CONFIG_DIR: process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude'),
});
try {
  const window = windowOf(desktop, await start());
  const picture = (name) => window.picture(join(qa, 'pictures', `${name}.png`));
  await until('The window', window.shown);
  await window.activate();
  const sends = async (text) => {
    await window.press(await window.find('Edit', 'Message'));
    await window.type(text);
    await window.click('Button', 'Send');
    const begun = () => {
      const last = reply();
      return last?.role === 'assistant' && last.id !== before;
    };
    await until('The reply', begun, 60_000);
  };
  const WAY = 'To the end';
  /** The lines the agent said so far that show, from the first. */
  const said = (all) =>
    all.filter(({ name, width }) => width && /^Next comes number \d+/.test(name));
  /** Everything the window tells, with whether the way back to the end is offered. */
  const looks = async () => {
    const all = await window.parts(/./);
    return { all, away: all.some(({ role, name }) => role === 'Button' && name === WAY) };
  };

  await sends(fills);
  /**
   * Where its list begins below what stands over the chat, whether it is told as one text or line by line, and
   * whether its agent numbered the items or put a dash before each.
   */
  const begins = ({ all }) => {
    const bar = all.find(({ name }) => name.startsWith('Side panel ('));
    const first = all.find(
      ({ role, name, width }) => role === 'Text' && width && /^(?:- )?1\b/.test(name),
    );
    return first && first.y - bar.y - bar.height;
  };
  // As it is written, a picture of each half second, the last of which is of before it ended.
  let written = 0;
  const filled = await whileItRuns(async () => {
    if (begins(await looks())) await picture(`written-${(written += 1)}`);
    await sleep(500);
  });
  assert(filled.blocks.filter(({ tool }) => tool).length > 2, 'it ran its commands first');
  await until('Its beginning', async () => {
    const seen = await looks();
    // Its work is a line above it, and a way to its end is offered.
    const below = seen.away && begins(seen);
    return below > 20 && below < 120 && seen.all.some(({ name }) => name === 'Work history');
  });
  await picture('begins');
  const place = begins(await looks());
  await sleep(1500);
  assert.equal(begins(await looks()), place, 'it stays there');
  pass('as its reply ended an answer longer than the window showed from where it begins');

  await sends(works);
  const clicks = { words: 0, margin: 0 };
  let lines = 0;
  await whileItRuns(async () => {
    const { all, away } = await looks();
    if (away) await picture('left');
    const count = clicks.words + clicks.margin;
    // A step that opens is read where it is, and has the chat stay with it.
    assert(!all.some(({ name }) => name === 'Exit code'), 'the check itself opened a step');
    assert(!away, `the chat stopped following its end after ${count} clicks`);
    const line = said(all).at(-1);
    lines = Math.max(lines, Number(line?.name.match(/\d+/)[0] ?? 0));
    // On what a command printed, some lines in a box high enough to be met while the chat moves, and in
    // the margin beside that. A step's own line would open it, and the line of its work, right over the
    // message box, go to what it did then.
    const ends = all.find(({ role, name }) => role === 'Edit' && name === 'Message').y - 90;
    const printed = all
      .filter(({ name, width }) => width && /127\.0\.0\.1[^]*\n/.test(name))
      .filter(({ y, height }) => y + height < ends)
      .at(-1);
    if (printed) {
      const on = clicks.words < clicks.margin ? 'words' : 'margin';
      const x = on === 'words' ? printed.x + printed.width / 4 : printed.x - 60;
      await desktop.click(Math.round(x), Math.round(printed.y + printed.height / 2));
      if (++clicks[on] === 4 && on === 'words') await picture('clicked');
    }
    await sleep(250);
  });
  const told = `${clicks.words} times on its words and ${clicks.margin} beside them`;
  // Those it said last show a few seconds after that.
  assert(clicks.words > 5 && lines > 6, `it was clicked ${told}, up to its line ${lines}`);
  // What it came to last shows a few seconds later, and the chat takes its time.
  await until('Its end', async () => {
    const { all, away } = await looks();
    assert(!away, 'the chat stopped following its end as its reply ended');
    const { y, height } = await window.shown();
    const answer = all.filter(({ name, width }) => width && name === 'Marimba').at(-1);
    return answer && answer.y > y && answer.y + answer.height < y + height;
  });
  await picture('ended');
  pass(`a chat clicked ${told} while its reply worked followed that to its end`);

  const { x, y, width, height } = await window.shown();
  const over = [Math.round(x + width * 0.6), Math.round(y + height * 0.4)];
  await until('The way back to the end', async () => {
    await desktop.wheel(...over, 3);
    return (await looks()).away;
  });
  await window.click('Button', WAY);
  await until('Its end', async () => {
    const { all, away } = await looks();
    const answer = all.filter(({ name, width }) => width && name === 'Marimba').at(-1);
    return !away && answer && answer.y > y && answer.y + answer.height < y + height;
  });
  await picture('back');
  pass('turned up it stayed, and the way back led to its end');
} finally {
  close();
  await leaveHome(home);
}
