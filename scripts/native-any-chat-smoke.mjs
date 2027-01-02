// Opt-in check of an agent that writes to chats it did not start (docs/promises/agents-and-chats.md) in the 2.0
// window with real agents: in a QA build on a Windows desktop nobody sees (native-app.mjs), one chat is told a
// number and put away in History. Another is asked for that number and only told what the first is about: its
// agent finds that chat, asks it, waits and answers. Then it is told to have that chat say a word, for the user,
// and to let it know something of its own, which must leave it at rest. Last it asks that chat while that works,
// and ends its reply: the answer has it go on.
//
//   node scripts/native-any-chat-smoke.mjs [--built] [--keep] [--codex]
//
// It runs ten short real replies with the CLI's own login, which CLAUDE_CONFIG_DIR or CODEX_HOME names where it
// is set: of Claude Haiku, or with --codex of GPT-6 Luna. All else is the check's own. Run it both ways after
// changing the texts of these tools, which models read and the mocks do not.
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
import { savedChat } from './saved-files.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const codex = process.argv.includes('--codex');
const qa = resolve(import.meta.dirname, `../artifacts/native-any-chat-qa${codex ? '-codex' : ''}`);
const provider = codex ? 'codex' : 'claude';
const cli = execFileSync('where.exe', [provider], { encoding: 'utf8', windowsHide: true })
  .split(/\r?\n/)
  .find((line) => /\.(exe|cmd)$/i.test(line));
assert(cli, `The ${provider} CLI is installed.`);

if (!process.argv.includes('--built')) build();
const { home, data } = freshHome(qa);
const others = seedChats(data, 3);
writeWorkspace(data, others, {
  ...emptyWorkspace,
  preferences: {
    lastProvider: provider,
    modelByProvider: { claude: 'haiku', codex: 'gpt-6-luna' },
    reasoningByProvider: { codex: { 'gpt-6-luna': 'low' } },
  },
});

/** The chats as the app saved them, without those it was given, the one that was begun first at the front. */
function saved() {
  try {
    const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
    const given = new Set(others.map(({ id }) => id));
    const chats = list.chats
      .filter(({ id }) => !given.has(id))
      .map((entry) => savedChat(data, entry));
    return chats.sort((one, other) => (one.createdAt < other.createdAt ? -1 : 1));
  } catch {
    // Replaced by a save meanwhile: read again with the next look.
    return [];
  }
}
const said = (message) =>
  message.blocks
    .filter((block) => block.type === 'markdown')
    .map((block) => block.text)
    .join('\n');
const replies = (chat) => (chat?.messages ?? []).filter(({ role }) => role === 'assistant');
/** The calls of a reply, as its record names them. */
const calls = (reply) => reply.blocks.flatMap(({ tool }) => (tool ? [tool] : []));
/** The reply `nth` of the chat `at` once it ended, which has to be as it should. */
const ended = (at, nth) =>
  until(
    `The end of reply ${nth + 1} of chat ${at + 1}`,
    () => {
      const reply = replies(saved()[at])[nth];
      assert(reply?.status !== 'error', JSON.stringify(reply?.error));
      return reply && reply.status !== 'running' ? reply : undefined;
    },
    240_000,
  );

// Of three digits, which nobody writes apart.
const number = 200 + Math.floor(Math.random() * 700);
const { desktop, start, close } = stage(home, {
  PATH: [
    join(process.env.SystemRoot, 'System32'),
    process.env.SystemRoot,
    dirname(cli),
    dirname(process.execPath),
  ].join(';'),
  ...(codex
    ? { CODEX_HOME: process.env.CODEX_HOME || join(homedir(), '.codex') }
    : { CLAUDE_CONFIG_DIR: process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude') }),
});
try {
  const window = windowOf(desktop, await start());
  const picture = (name) => window.picture(join(qa, 'pictures', `${name}.png`));
  const write = async (text) => {
    await window.press(await window.find('Edit', 'Message'));
    await window.type(text);
    await window.click('Button', 'Send');
  };
  const row = async (chat) => {
    const named = `^${chat.title.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(, |$)`;
    const parts = await window.parts('Button', new RegExp(named));
    return parts.find((part) => part.width);
  };
  const says = async (chat) => (await row(chat))?.name;
  await until('The window', window.shown);
  await window.activate();
  // Its title is made of what it was asked first, which must not say the number, nor what to answer with: that
  // became the title itself.
  await write(
    'We look after the lighthouse of Cabo Frio together: its lamp, its door and its paint. What does its lamp need most? One short line, without any tool.',
  );
  await ended(0, 0);
  await until('A title that says what it is about', () =>
    /lighthouse|cabo frio/i.test(saved()[0].title),
  );
  await write(
    `Its stairs have ${number} steps, as I counted. Use no tool, and answer with exactly the word Kept.`,
  );
  assert.match(said(await ended(0, 1)), /Kept/i);
  await window.click('Button', /^Move to history \(/);
  await until('It is put away', () => saved()[0]?.archived);
  pass('a chat was told a number, and rests in History');

  await window.key(0x4e, [0x11]);
  await write(
    'My chat about the lighthouse of Cabo Frio knows how many steps its stairs have. Find that chat and ask it for that number, rather than read it there, and tell me the number as soon as it answered you, within this same reply.',
  );
  const answer = await ended(1, 0);
  assert.match(said(answer), new RegExp(String(number)), said(answer));
  const [asked, asker] = saved();
  const question = asked.messages[4];
  assert.equal(question.answerTo, asker.id, JSON.stringify(question));
  assert.deepEqual(question.senders, [{ chatId: asker.id, name: question.senders[0].name }]);
  assert.equal(asked.archived, false, 'it is back in Chats');
  assert.equal(asked.startedBy, undefined);
  assert.match(said(replies(asked)[2]), new RegExp(String(number)));
  const names = calls(answer).map(({ name }) => name);
  for (const name of ['Message a chat', 'Wait for chats', 'Message from another chat'])
    assert(names.includes(name), `${name}: ${names.join(', ')}`);
  assert(names.includes('List chats') || names.includes('Read a chat'), names.join(', '));
  pass(`its agent found that chat, asked it, waited and answered (${names.join(', ')})`);
  await until('Its row, as it was', async () => (await says(asked)) === asked.title);
  await picture('answered');
  pass('the chat that answered is back in Chats, and tells its user of nothing');

  await write(
    `Now tell that same chat, from me, that it should answer with exactly the word Lantern. I read its answer there myself, so do not wait for it: answer with exactly the word Told.`,
  );
  assert.match(said(await ended(1, 1)), /Told/i);
  assert.match(said(await ended(0, 3)), /Lantern/i);
  const wish = saved()[0].messages[6];
  assert.equal(wish.answerTo, undefined, JSON.stringify(wish));
  assert.equal(wish.senders[0].chatId, asker.id);
  await until('Its row, with something new', async () =>
    (await says(asked))?.endsWith(', new reply'),
  );
  await picture('told');
  pass('what the user had it write there is theirs to read');

  // What the user has it tell a chat does start that, so this has to be word of its own.
  await write(
    'The lighthouse is blue now. Send that chat a note of that, once: from yourself and not from me, for nobody needs anything from it. If it is not sent, leave it at that. Then answer with exactly the word Done.',
  );
  const noted = await ended(1, 2);
  assert.match(said(noted), /Done/i);
  const notes = calls(noted).filter(({ name }) => name === 'Message a chat');
  assert(notes.length, 'its agent tried to send it');
  assert(
    notes.every(({ status }) => status === 'error'),
    JSON.stringify(notes),
  );
  await sleep(4_000);
  assert.equal(saved()[0].messages.length, 8, 'a note started it');
  pass(`a note that needs nothing left it at rest (${notes.length} not sent)`);

  await window.press(await row(asked));
  await write(
    'The lamp of the lighthouse is green. Run exactly this command, once and in the foreground, and wait for it: node -e "setTimeout(() => {}, 40000)". If another chat asks you something meanwhile, write its answer back to it. Then answer with exactly the word Watched.',
  );
  await until('Its command', () => replies(saved()[0])[4]?.status === 'running');
  await sleep(6_000);
  await window.press(await row(asker));
  await write(
    'That chat works now. Ask it for the color of its lamp, which you need, and end this reply at once with exactly the word Asked, without waiting for it. Once its answer reaches you, answer me with exactly that color, in one word.',
  );
  assert.match(said(await ended(1, 3)), /Asked/i);
  // It knows what reached it for that answer, rather than wait for it or ask again.
  const went = await ended(1, 4);
  assert.match(said(went), /^\W*green\b/i, said(went));
  // What that chat wrote back as it worked comes as that. One that ended its reply before it read the
  // question went on with it, and its reply to that comes.
  const came = saved()[1].messages.at(-2);
  const [sender] = came.senders;
  assert.equal(sender.chatId, asked.id);
  assert(came.askedFor ? !sender.result : sender.result === 'complete', JSON.stringify(came));
  assert.match(said(await ended(0, 4)), /Watched/i);
  // It comes once, however that chat goes on.
  await sleep(6_000);
  assert.equal(replies(saved()[1]).length, 5, 'its answer came again');
  assert.equal(replies(saved()[0]).length, came.askedFor ? 5 : 6, 'it was asked again');
  await picture('went-on');
  const how = came.askedFor ? 'written back as it worked' : 'once its own reply had ended';
  pass(`one that asked a working chat, and ended its reply, goes on with the answer (${how})`);
} finally {
  close();
  await leaveHome(home);
}
