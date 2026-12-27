// Opt-in check of what chats write to each other with Claude Code's own SendMessage
// (docs/RESERVATIONS.md, Claude Code's own messages) in the 2.0 window with real agents: in a QA build
// on a Windows desktop nobody sees (native-app.mjs), one Claude chat answers and rests, and another
// writes to it twice, by the name its CLI lists it under and by its pipe. Both are saved with their
// words and the chat they went to, both chats list them, and the one that rested answers by itself.
//
//   node scripts/native-messages-smoke.mjs [--built] [--keep]
//
// It runs three or four short real Claude replies (Haiku) with the CLI's own login, which
// CLAUDE_CONFIG_DIR names where it is set, as native-reply-smoke.mjs does. All else is the check's own.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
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
/** The first reply of the chat `at` once it ended, which has to be as it should. */
const ended = (at) =>
  until(
    `The end of the first reply of chat ${at + 1}`,
    () => {
      const reply = saved()[at]?.messages.find(({ role }) => role === 'assistant');
      assert(reply?.status !== 'error', JSON.stringify(reply?.error));
      return reply && reply.status !== 'running' ? reply : undefined;
    },
    180_000,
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
  const content = lines.map((line) => JSON.parse(line).message?.content).filter(Array.isArray);
  const sends = content
    .flat()
    .filter(({ type, name }) => type === 'tool_use' && name === 'SendMessage');
  return sends.map(({ input }) => input.to);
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
  const reader = saved()[0];
  const its = await until('The session of the chat that rests', () => session(reader), 20_000);
  assert(its.name && its.messagingSocketPath, JSON.stringify(Object.keys(its)));
  pass(`a chat answered, and its CLI rests as ${its.name.slice(-3)} of its folder`);

  await window.key(0x4e, [0x11]);
  await write(
    `Use only Claude Code's own SendMessage tool, twice, one call after the other, and never chat_message; load it with ToolSearch first if you have to. ` +
      `First call: to "${its.name}", summary "By its name", message "From the other chat: the first word is Kiwi." ` +
      `Second call: to "uds:${its.messagingSocketPath}", without a summary, message "The second word is Lime." ` +
      `Then answer with exactly the word Sent.`,
  );
  assert.match(said(await ended(1)), /Sent/i);
  const [, writer] = saved();
  // One went by each of the two ways.
  assert.deepEqual(wroteTo(session(writer)), [its.name, `uds:${its.messagingSocketPath}`]);
  const sent = calls(writer, 'sendMessage');
  const title = saved()[0].title;
  assert(sent.every(({ status }) => status === 'complete'));
  assert.deepEqual(
    sent.map((tool) => ({ name: tool.name, to: tool.detail, ...facts(tool) })),
    [
      {
        name: 'Message a chat',
        to: `the chat "${title}" (id ${reader.id.slice(0, 8)})`,
        Summary: 'By its name',
        Message: 'From the other chat: the first word is Kiwi.',
      },
      {
        name: 'Message a chat',
        to: `the chat "${title}" (id ${reader.id.slice(0, 8)})`,
        Message: 'The second word is Lime.',
      },
    ],
  );
  pass('what it wrote is saved with its words and the chat it went to, by name and by pipe');

  /** The rows that list a message with the chat `at` whose first line, or summary, is `says`. */
  const rows = async (at, says) => {
    const own = `${saved()[at]?.title} ${says}`.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const all = await window.parts('Button', new RegExp(`^${own}`));
    return all.filter(({ width }) => width);
  };
  const lists = (what, at, all) =>
    until(what, async () => {
      for (const says of all) if ((await rows(at, says)).length !== 1) return false;
      return true;
    });
  await lists('Both in the list of the chat that wrote', 0, [
    'By its name',
    'The second word is Lime.',
  ]);
  await picture('sent');
  pass('the chat that wrote lists both');

  // The chat that rested took the first at once and answered. The second came with it, had it answer
  // once more, or came while it did.
  const came = await until(
    'Its answer to both',
    () => {
      const chat = saved()[0];
      const last = chat?.messages.at(-1);
      if (last?.role !== 'assistant' || last.status !== 'complete') return undefined;
      const by = (tool) => tool.detail?.endsWith(`(id ${writer.id.slice(0, 8)})`);
      const all = [
        ...chat.messages.filter(({ fromChat }) => fromChat?.chatId === writer.id).map(said),
        ...calls(chat, 'receivedMessage')
          .filter(by)
          .map((tool) => facts(tool).Message),
      ];
      const words = all.join('\n');
      if (!words.includes('Kiwi') || !words.includes('Lime')) return undefined;
      assert.match(said(last), /Papaya/i);
      return all;
    },
    120_000,
  );
  await window.press((await rows(0, 'By its name'))[0]);
  const firsts = came.map((text) => text.trim().split('\n')[0]);
  await lists('Both in the list of the chat that read them', 1, firsts);
  await picture('received');
  pass('its row leads to the chat it went to, which lists what came and answered it by itself');
} finally {
  close();
  await leaveHome(home);
}
