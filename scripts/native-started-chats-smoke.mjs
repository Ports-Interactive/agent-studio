// Opt-in check of the chats agents start (docs/CAPABILITIES.md, Chats agents start) in the 2.0 window
// with a real agent: in a QA build on a Windows desktop nobody sees (native-app.mjs), a Claude chat
// starts another and ends its reply, which then names it in its Work history alone. While that one
// works it lies under the chat's row, which waits for it, and neither has finished. As it ends its row
// leaves and the chat beneath comes up to its place, with the pointer over the chat all the while; its
// chat goes on by itself with what it answered, and the side panel's Work still lists it and opens it.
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
  seedChats,
  sleep,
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
const [beside] = seedChats(data, 1);
writeWorkspace(data, [beside], {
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
    const all = list.chats.map((entry) =>
      JSON.parse(readFileSync(join(data, 'chats', entry.file), 'utf8')),
    );
    const chats = all.filter(({ id }) => id !== beside.id);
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
  /** The row of the chat it started, in the sidebar, where the side panel has one of that name: what
   * it says after the title tells its state. */
  const row = async () => {
    const { x, width: all } = await window.shown();
    const named = await window.parts('Button', new RegExp(`^${title}(, |$)`));
    return named.find((part) => part.width && part.x < x + all / 5);
  };
  /** What the chats do, as the line Now tells it, and what a chat's row says of it. */
  const now = async () => (await window.parts('Button', /^Now, /))[0]?.name;
  const says = async (chat) =>
    (await window.parts('Button', new RegExp(`^${chat}(, |$)`))).find((part) => part.width)?.name;

  await until('The window', window.shown);
  await window.activate();
  // Another chat stands beneath, from History, where the start of the app moved it.
  await window.click('TabItem', /^History/);
  await window.click('Button', new RegExp(`^Move ${beside.title}.* back to Chats$`));
  await window.click('TabItem', /^Chats/);
  /** Where the row beneath begins once nothing moves, and how high it is. */
  const beneath = async () => {
    let last;
    return until('The rest of the row beneath', async () => {
      const [own] = await window.parts('Button', new RegExp(`^${beside.title}(, |$)`));
      const rests = own?.width && own.y === last;
      last = own?.y;
      await sleep(150);
      return rests && own;
    });
  };
  await window.press(await window.find('Edit', 'Message'));
  await window.type(ask);
  await window.click('Button', 'Send');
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
  await until('What its chat waits for', async () =>
    (await says(saved().starter.title))?.endsWith(`, waits for ${title}`),
  );
  assert.equal(await now(), 'Now, 0 need you, 0 working, 1 waiting, 0 finished');
  await picture('works');
  const pushed = await beneath();
  assert(pushed.y > (await row()).y, 'the other chat stands beneath it');
  pass('while it works it lies under the chat’s row, which waits for it');

  // The reply that started it ended, so it has no card of it: a card says its state after a space.
  // What names chats may have begun the name of its starter with the same words.
  const cards = async () => {
    const named = await window.parts('Button', new RegExp(`^${title} `));
    return named.filter(({ name }) => !name.startsWith(saved().starter.title));
  };
  assert.deepEqual(await cards(), []);
  await window.click('Button', 'Work history');
  await until('What started it', async () => {
    const lines = await window.parts('Button', new RegExp(`^Started the chat ${title}( |$)`));
    return lines.length === 1;
  });
  await picture('history');
  assert.deepEqual(await cards(), []);
  await window.click('Button', 'Work history');
  pass('the reply that started it shows no card of it once it ended, and its work names it');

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
  // Nobody is in the list: until 2.0.3 the room of what left it stood there until the pointer came by.
  const up = pushed.y - (await beneath()).y;
  assert(up > pushed.height * 0.7 && up < pushed.height * 1.1, `the row beneath came up by ${up}`);
  pass(`the chat beneath came up by ${up} pixels as its row left`);
  assert.equal(await now(), 'Now, 0 need you, 0 working, 0 waiting, 0 finished', 'it is read');
  await picture('ended');
  pass('its row left as it ended, and its chat waits no more');

  // It stands among what has finished, on the tab Work beside the chat, with what it answered.
  await window.click('Button', new RegExp(`^${title}, Mango`));
  await until('Its row while it is on screen', row);
  await picture('opened');
  pass('the side panel lists it for good and opens it');
} finally {
  close();
  await leaveHome(home);
}
