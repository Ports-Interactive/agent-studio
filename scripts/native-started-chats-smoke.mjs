// Opt-in check of the chats agents start (docs/CAPABILITIES.md, Chats agents start) in the 2.0 window
// with a real agent: in a QA build on a Windows desktop nobody sees (native-app.mjs), a Claude chat
// starts another and ends its reply. While that one works it lies under the chat's row, and neither
// counts as pending. As it ends its row leaves, its chat goes on by itself with what it answered and
// counts alone, and Sub-chats in the chat's toolbar still lists it and opens it.
//
//   node scripts/native-started-chats-smoke.mjs [--built] [--keep]
//
// It runs three short real Claude replies (Haiku) with the CLI's own login, which CLAUDE_CONFIG_DIR
// names where it is set, as native-reply-smoke.mjs does. All else is the check's own.
// started-chats-native-smoke.mjs does more with the tools themselves, in 1.x's window.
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
  stage,
  until,
  windowOf,
  writeWorkspace,
} from './native-app.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const qa = resolve(import.meta.dirname, '../artifacts/native-started-chats-qa');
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

/** The chat that starts the other, and that one once it is there, as the app saved them. */
function saved() {
  try {
    const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
    const chats = list.chats.map((entry) =>
      JSON.parse(readFileSync(join(data, 'chats', entry.file), 'utf8')),
    );
    return {
      starter: chats.find((chat) => !chat.startedBy),
      started: chats.find((chat) => chat.startedBy),
    };
  } catch {
    // Replaced by a save meanwhile: read again with the next look.
    return {};
  }
}
const said = (message) =>
  message.blocks
    .filter((block) => block.type === 'markdown')
    .map((block) => block.text)
    .join('\n');
const replies = (chat) => (chat?.messages ?? []).filter(({ role }) => role === 'assistant');
/** The reply `at` of a chat once it ended, which has to be as it should. */
const ended = (which, at) =>
  until(
    `The end of reply ${at + 1} of the chat ${which === 'started' ? 'it started' : 'that starts one'}`,
    () => {
      const reply = replies(saved()[which])[at];
      assert(reply?.status !== 'error', JSON.stringify(reply?.error));
      return reply && reply.status !== 'running' ? reply : undefined;
    },
    180_000,
  );

const title = 'Slow fruit';
const work =
  'Run the shell command `ping -n 25 127.0.0.1` once, which takes about 25 seconds, then answer with exactly the word Mango and nothing else.';
const ask = `Your only tool call in this turn is one chat_start, with title "${title}", model "haiku" and message "${work}" Never call chat_wait or chat_read. As soon as chat_start returned, end your turn by answering with exactly the word Started. Later a new message brings you the reply of that chat: answer that message with only the word the chat replied.`;
const { desktop, start, close } = stage(home, {
  PATH: [join(process.env.SystemRoot, 'System32'), process.env.SystemRoot, dirname(claude)].join(
    ';',
  ),
  CLAUDE_CONFIG_DIR: process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude'),
});
try {
  const window = windowOf(desktop, await start());
  const picture = (name) => window.picture(join(qa, 'pictures', `${name}.png`));
  /** The row of the chat it started, in the sidebar, where the reply that started it has a card of
   * that name: what it says after the title tells its state. */
  const row = async () => {
    const { x, width: all } = await window.shown();
    const named = await window.parts('Button', new RegExp(`^${title}(, |$)`));
    return named.find((part) => part.width && part.x < x + all / 5);
  };
  /** How many chats wait for their reader, as it is read aloud: the badge itself has no name. */
  const pending = async () => (await window.parts(/./, /pending chats$/))[0]?.name;

  await until('The window', window.shown);
  await window.activate();
  await window.press(await window.find('Edit', 'Message'));
  await window.type(ask);
  await window.click('Button', 'Send message');
  const first = await ended('starter', 0);
  assert.match(said(first), /Started/i);
  const { starter, started } = saved();
  assert.equal(started.title, title);
  assert.equal(started.startedBy.chatId, starter.id);
  assert.equal(replies(started)[0].status, 'running', 'it works on, its starter having ended');
  // What the agent wrote there is saved as its own words, which bring no result (1.5.10 to 2.0.1
  // saved one).
  const [asked] = started.messages[0].senders;
  assert.deepEqual(Object.keys(asked).sort(), ['chatId', 'name']);
  assert.equal(asked.chatId, starter.id);
  pass('a real agent started a chat and ended its reply');

  await until('Its row', row);
  assert.equal(await pending(), '0 pending chats', 'the chat it works for has not finished');
  await picture('works');
  pass('while it works it lies under the chat’s row, and neither counts as pending');

  const answer = await ended('started', 0);
  assert.match(said(answer), /Mango/i);
  const woken = await ended('starter', 1);
  assert.match(said(woken), /Mango/i);
  const { messages } = saved().starter;
  const brought = messages[messages.findIndex(({ id }) => id === woken.id) - 1];
  assert.deepEqual(brought.senders, [{ chatId: started.id, name: title, result: 'complete' }]);
  assert.match(said(brought), /has finished\. Its reply:/);
  assert(said(brought).includes(said(answer).trim()), said(brought));
  pass('its answer woke the chat, which went on with it by itself');

  await until('The end of its row', async () => !(await row()));
  await until('The badge', async () => (await pending()) === '1 pending chats');
  await picture('ended');
  pass('its row left as it ended, and the chat counts alone');

  await window.click('ComboBox', 'Sub-chats');
  const listed = await window.find('ListItem', new RegExp(`^${title}, Finished`));
  await picture('listed');
  await window.press(listed);
  await until('Its row while it is on screen', row);
  await until('The chat it works for, named above it', async () =>
    (await window.parts(/./, /^Sub-chat of/)).some(({ width }) => width),
  );
  assert.equal(await pending(), '1 pending chats');
  await picture('opened');
  pass('Sub-chats lists it for good and opens it');
} finally {
  close();
  await leaveHome(home);
}
