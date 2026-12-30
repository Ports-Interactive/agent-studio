// Opt-in check of what chats write to each other with Claude Code's own SendMessage
// (docs/promises/agents-and-chats.md) in the 2.0 window with real agents: in a QA build
// on a Windows desktop nobody sees (native-app.mjs), one Claude chat answers and rests, and another
// writes to it by the name its CLI lists it under, once that is answered by its pipe, and then twice
// at once. All are saved with their words and the chat they went to, both chats list them, and the one
// that rested answers each by itself, the last too, whose turn begins as the one before it ends, unless it
// read the two in one. It is out of sight then, of which an app alerts its user, but no check's does.
//
//   node scripts/native-messages-smoke.mjs [--built] [--keep]
//
// It runs up to eight short real Claude replies (Haiku) with the CLI's own login, which
// CLAUDE_CONFIG_DIR names where it is set, as native-reply-smoke.mjs does. All else is the check's own.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import {
  alertsSent,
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
const qa = resolve(import.meta.dirname, '../artifacts/native-messages-qa');
const claude = execFileSync('where.exe', ['claude'], { encoding: 'utf8', windowsHide: true })
  .split(/\r?\n/)
  .find((line) => line.toLowerCase().endsWith('claude.exe'));
assert(claude, 'The Claude CLI is installed.');
const config = process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude');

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

/** The chats as the app saved them, the one that was begun first at the front. */
function saved() {
  try {
    const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
    const chats = list.chats.map((entry) =>
      JSON.parse(readFileSync(join(data, 'chats', entry.file), 'utf8')),
    );
    return chats.sort((one, other) => (one.createdAt < other.createdAt ? -1 : 1));
  } catch {
    // Replaced by a save meanwhile: read again with the next look.
    return [];
  }
}
/** So many of them, once no save is under way. */
const all = (count) =>
  until(`${count} saved chats`, () => {
    const chats = saved();
    return chats.length === count && chats;
  });
const said = (message) =>
  message.blocks
    .filter((block) => block.type === 'markdown')
    .map((block) => block.text)
    .join('\n');
/** The calls of a chat's replies that did `operation`, and the facts of one. */
const calls = (chat, operation) =>
  chat.messages
    .flatMap(({ blocks }) => blocks)
    .map(({ tool }) => tool)
    .filter((tool) => tool?.operation === operation);
const facts = (tool) => Object.fromEntries(tool.facts.map(({ label, value }) => [label, value]));
/** The reply `nth` of the chat `at` once it ended, which has to be as it should. */
const ended = (at, nth = 0) =>
  until(
    `The end of reply ${nth + 1} of chat ${at + 1}`,
    () => {
      const replies = saved()[at]?.messages.filter(({ role }) => role === 'assistant') ?? [];
      assert(
        replies.every(({ status }) => status !== 'error'),
        JSON.stringify(replies.at(-1)),
      );
      return replies[nth]?.status === 'complete' ? replies[nth] : undefined;
    },
    120_000,
  );
/** What the chat's CLI keeps of its session, as it lists itself for others. */
const session = (chat) => {
  const folder = join(config, 'sessions');
  const listed = readdirSync(folder).filter((name) => name.endsWith('.json'));
  const sessions = listed.map((name) => {
    try {
      return JSON.parse(readFileSync(join(folder, name), 'utf8'));
    } catch {
      return {};
    }
  });
  return sessions.find(({ cwd }) => cwd?.includes(chat.id));
};
/** Whom the calls of SendMessage in a session's transcript wrote to, as its agent did. */
const wroteTo = ({ sessionId }) => {
  const projects = join(config, 'projects');
  const files = readdirSync(projects).map((name) => join(projects, name, `${sessionId}.jsonl`));
  const lines = readFileSync(files.find(existsSync), 'utf8').split('\n').filter(Boolean);
  // Each call is there a second time, among what the CLI sent to its provider.
  const said = lines.map((line) => JSON.parse(line)).filter(({ type }) => type === 'assistant');
  const parts = said.flatMap(({ message }) => message.content);
  return parts.filter(({ name }) => name === 'SendMessage').map(({ input }) => input.to);
};

const rests =
  'Answer this message, and every later one, with exactly the word Papaya. Use no tool.';
const { desktop, start, close } = stage(home, {
  PATH: [join(process.env.SystemRoot, 'System32'), process.env.SystemRoot, dirname(claude)].join(
    ';',
  ),
  CLAUDE_CONFIG_DIR: config,
});
try {
  const window = windowOf(desktop, await start());
  const picture = (name) => window.picture(join(qa, 'pictures', `${name}.png`));
  const write = async (text) => {
    await window.press(await window.find('Edit', 'Message'));
    await window.type(text);
    await window.click('Button', 'Send');
  };
  await until('The window', window.shown);
  await window.activate();
  await write(rests);
  assert.match(said(await ended(0)), /Papaya/i);
  // What goes to it is saved with the name it has by then, which can come after its first reply.
  const named = () => ['generated', 'fallback'].includes(saved()[0]?.titleStatus);
  await until('Its name', named, 60_000);
  const [reader] = await all(1);
  const its = await until('The session of the chat that rests', () => session(reader), 20_000);
  assert(its.name && its.messagingSocketPath, JSON.stringify(Object.keys(its)));
  pass(`a chat answered, and its CLI rests as ${its.name.slice(-3)} of its folder`);

  const pipe = `uds:${its.messagingSocketPath}`;
  // What each of its messages asks for.
  const asks = [
    [
      {
        to: its.name,
        summary: 'By its name',
        text: 'From the other chat: the first word is Kiwi.',
      },
    ],
    [{ to: pipe, text: 'The second word is Lime.' }],
    [
      { to: pipe, text: 'The third word is Plum.' },
      { to: pipe, text: 'The fourth word is Fig.' },
    ],
  ];
  const ways = asks.flat();
  await window.key(0x4e, [0x11]);
  let sentSoFar = 0;
  let came = [];
  let turns = 0;
  for (const [nth, sends] of asks.entries()) {
    const each = sends.map(
      ({ to, summary, text }) =>
        `to "${to}", ${summary ? `summary "${summary}"` : 'without a summary'}, message "${text}"`,
    );
    await write(
      `Use only Claude Code's own SendMessage tool, ${sends.length > 1 ? 'both calls in one and the same message of yours' : 'once'}, and never chat_message; load it with ToolSearch first if you have to. ` +
        `Send ${each.join(' and ')} Then answer with exactly the word Sent.`,
    );
    assert.match(said(await ended(1, nth)), /Sent/i);
    sentSoFar += sends.length;
    // The chat that rested reads each at once, as a message of that chat's, and answers it. Two that
    // come within the same moment it may read as one.
    const texts = ways.slice(0, sentSoFar).map((way) => way.text);
    came = await until(
      'Its answer to each',
      () => {
        const [chat, other] = saved();
        if (!other) return undefined;
        const from = chat.messages.filter(({ fromChat }) => fromChat);
        const replies = chat.messages.filter(({ role }) => role === 'assistant');
        const answered = replies.every(
          (reply) => reply.status === 'complete' && /Papaya/i.test(said(reply)),
        );
        if (!answered || replies.length !== from.length + 1) return undefined;
        assert(from.every(({ fromChat }) => fromChat.chatId === other.id));
        const heard = from.map(said);
        return heard.join('\n\n') === texts.join('\n\n') && heard;
      },
      60_000,
    );
    const how = ['by name', 'by pipe', 'twice at once'][nth];
    pass(`the chat that rested read what went to it ${how}, and answered`);
    if (came.length - turns < sends.length)
      console.log('note - it read both in one turn, so none began as a reply ended');
    turns = came.length;
  }
  const [{ title }, writer] = await all(2);
  assert.deepEqual(
    wroteTo(session(writer)),
    ways.map(({ to }) => to),
  );
  const sent = calls(writer, 'sendMessage');
  assert(sent.every(({ status }) => status === 'complete'));
  assert.deepEqual(
    sent.map((tool) => ({ name: tool.name, to: tool.detail, ...facts(tool) })),
    ways.map(({ summary, text }) => ({
      name: 'Message a chat',
      to: `the chat "${title}" (id ${reader.id.slice(0, 8)})`,
      ...(summary && { Summary: summary }),
      Message: text,
    })),
  );
  pass('what it wrote is saved with its words and the chat it went to');

  /** The rows that list a message with the chat `at` whose first line, or summary, is `says`. */
  const rows = async (at, says) => {
    // One its agent found no name for goes by its first words, which can end in a space.
    const own = `${saved()[at]?.title.trim()} ${says}`.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const parts = await window.parts('Button', new RegExp(`^${own}`));
    return parts.filter(({ width }) => width);
  };
  const lists = (what, at, texts) =>
    until(what, async () => {
      for (const says of texts) if ((await rows(at, says)).length !== 1) return false;
      return true;
    });
  const says = ways.map(({ summary, text }) => summary ?? text);
  await lists('All in the list of the chat that wrote', 0, says);
  await picture('sent');
  pass('the chat that wrote lists them');

  await window.press((await rows(0, says[0]))[0]);
  await lists(
    'All in the list of the chat that read them',
    1,
    came.map((text) => text.split('\n')[0]),
  );
  await picture('received');
  pass('a row leads to the chat its message went to, which lists what came');
  assert.equal(alertsSent(data), 0, 'the chat out of sight alerted the user of this computer');
  pass('the user of this computer was sent no alert');
} finally {
  close();
  await leaveHome(home);
}
