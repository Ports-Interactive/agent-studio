// Opt-in check of the 2.0 window with a real agent: an answer longer than the window shows from where it
// begins, and a chat follows its end while its reply works step after step, also for whoever clicks in it
// meanwhile, on its words and beside them (reported 2026-12-26: "everytime I click anywhere on the chat it
// stop automatically scrolling even though I'm still "full scrolled" at the bottom"). Turned up, the wheel
// has it stay, and the way back leads to its end. In a QA build on a Windows desktop nobody sees
// (native-app.mjs).
//
//   node scripts/native-follow-smoke.mjs [--built] [--keep]
//
// It runs two real Claude replies (Haiku: a list longer than the window, then ten short `ping`s one
// after another) with the CLI's own login, which CLAUDE_CONFIG_DIR names where it is set, as
// native-reply-smoke.mjs does. All else is its own.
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

// Longer than the window, so that whatever comes after it moves the chat.
const fills = 'Write the numbers from 1 to 70, each as a list item of its own, and nothing else.';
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
    const last = reply()?.id;
    await window.press(await window.find('Edit', 'Message'));
    await window.type(text);
    await window.click('Button', 'Send');
    await until('The reply', () => reply()?.role === 'assistant' && reply().id !== last, 60_000);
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
  await until('A long reply', () => reply()?.status === 'complete', 90_000);
  await until('Its beginning', async () => {
    const { all, away } = await looks();
    // Below what stands over the chat by a little, whether it is told as one text or line by line.
    const bar = all.find(({ name }) => name.startsWith('Side panel ('));
    const first = all.find(
      ({ role, name, width }) => role === 'Text' && width && /^1\b/.test(name),
    );
    const below = first && first.y - bar.y - bar.height;
    return !away && below > 20 && below < 120;
  });
  await picture('begins');
  pass('an answer longer than the window shows from where it begins');

  await sends(works);
  const clicks = { words: 0, margin: 0 };
  let lines = 0;
  while (reply()?.status === 'running') {
    const { all, away } = await looks();
    if (away) await picture('left');
    const count = clicks.words + clicks.margin;
    // A step that opens is read where it is, and has the chat stay with it.
    assert(!all.some(({ name }) => name === 'Exit code'), 'the check itself opened a step');
    assert(!away, `the chat stopped following its end after ${count} clicks`);
    const line = said(all).at(-1);
    lines = Math.max(lines, Number(line?.name.match(/\d+/)[0] ?? 0));
    // On what a command printed, some lines in a box high enough to be met while the chat moves, and in
    // the margin beside that. A step's own line would open it.
    const printed = all
      .filter(({ name, width }) => width && /127\.0\.0\.1[^]*\n/.test(name))
      .at(-1);
    if (printed) {
      const on = clicks.words < clicks.margin ? 'words' : 'margin';
      const x = on === 'words' ? printed.x + printed.width / 4 : printed.x - 60;
      await desktop.click(Math.round(x), Math.round(printed.y + printed.height / 2));
      if (++clicks[on] === 4 && on === 'words') await picture('clicked');
    }
    await sleep(250);
  }
  assert.equal(reply().status, 'complete', reply().error);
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
