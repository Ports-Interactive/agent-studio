// Opt-in check of the 2.0 window with a real agent: in a QA build on a
// Windows desktop nobody sees (native-app.mjs), a new chat is written and sent, its reply runs a
// command and answers, a message queued behind it goes by itself, and the window shows all of it, as
// the app saved it. A window built again meanwhile shows the reply go on, and its command, opened, what
// that prints as it prints it. Then the app starts again on that chat as 2.0.0 left the ones of 1.x it
// refused, and the next message goes on in its session. The command that one runs only reads a file, which
// the window and the time of the reply tell as a read, and the task it ends was made before, so that its
// reply has the whole plan. Last it runs tests, which the window counts as they end, without a press.
//
//   node scripts/native-reply-smoke.mjs [--built] [--keep]
//
// It runs four real Claude replies (Haiku: three shell commands, a word or two) with the CLI's own
// login, which CLAUDE_CONFIG_DIR names where it is set, as app-sends-native-smoke.mjs does. All else
// is the check's own.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import {
  build,
  emptyWorkspace,
  freshHome,
  identifier,
  leaveHome,
  namedId,
  pass,
  running,
  stage,
  until,
  windowOf,
  writeWorkspace,
} from './native-app.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const qa = resolve(import.meta.dirname, '../artifacts/native-reply-qa');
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

/** The one chat and what waits behind its reply, as the app saved them. */
function saved() {
  try {
    const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
    const [entry] = list.chats;
    if (!entry) return { messages: [], queue: [] };
    const chat = JSON.parse(readFileSync(join(data, 'chats', entry.file), 'utf8'));
    return { messages: chat.messages, title: chat.title, queue: list.rest?.queuedMessages ?? [] };
  } catch {
    // Replaced by a save meanwhile: read again with the next look.
    return { messages: [], queue: [] };
  }
}
const said = (message) =>
  message.blocks
    .filter((block) => block.type === 'markdown')
    .map((block) => block.text)
    .join('\n');

const PINGS = 25;
const first = `Run the shell command \`ping -n ${PINGS} 127.0.0.1\` once in the foreground, which takes about ${PINGS} seconds, then answer with exactly the word Marimba.`;
const second =
  'Make two tasks with TaskCreate, the first with the subject Alpha and the second with the subject Beta, ' +
  'and set Alpha to in_progress with TaskUpdate. Leave both as they are then. ' +
  'Which word did I ask you to answer with? Answer with that word alone, in capitals.';
/** How far a reply says its agent is. */
const steps = (reply) => reply.plan?.steps.map(({ title, status }) => `${title} ${status}`);
const config = process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude');
const { desktop, start, close } = stage(home, {
  PATH: [join(process.env.SystemRoot, 'System32'), process.env.SystemRoot, dirname(claude)].join(
    ';',
  ),
  CLAUDE_CONFIG_DIR: config,
});
try {
  const app = await start();
  const window = windowOf(desktop, app);
  const picture = (name) => window.picture(join(qa, 'pictures', `${name}.png`));
  const shows = (what, text, timeout) =>
    until(what, async () => (await window.parts(/./, text)).some(({ width }) => width), timeout);

  await until('The window', window.shown);
  await window.activate();
  const message = await window.find('Edit', 'Message');
  await window.press(message);
  await window.type(first);
  await picture('written');
  // Once this computer's Claude reads as ready.
  await window.click('Button', 'Send');
  await until('The reply', () => saved().messages[1]?.status === 'running', 60_000);
  assert.equal(said(saved().messages[0]), first);
  pass('a new chat was made, its message sent, and its reply runs');

  // The next one waits behind it, and the window is built again on both.
  await window.press(await window.find('Edit', 'Message'));
  await window.type(second);
  await window.key(0x0d);
  await until('The queued message', () => saved().queue[0]?.text === second, 15_000);
  await picture('running');
  const before = (await window.shown()).window;
  await window.key(0x52, [0x11, 0xa2]);
  await until('The window built again', async () => {
    const now = await window.shown();
    return now && now.window !== before;
  });
  await window.activate();
  pass('a message waits behind the reply, which a window built again goes on showing');

  // Its command is opened while it runs. Claude Code says after some seconds where one prints.
  const command = () => saved().messages[1]?.blocks.find(({ tool }) => tool?.commandRun)?.tool;
  /** How many answers of the ping show in what the open command printed, a box of its own once it is long. */
  const answers = async () => {
    const [printed] = await window.parts(/./, /^Output text\b/);
    const text = `${printed?.name} ${printed?.value}`;
    return text.match(/127\.0\.0\.1: bytes=32/g)?.length ?? 0;
  };
  await until('The command', () => command()?.status === 'running', 60_000);
  await window.click('Button', new RegExp(`ping -n ${PINGS}`));
  const seen = [];
  await until(
    'More of what it prints',
    async () => {
      const count = await answers();
      if (count > (seen.at(-1) ?? 0)) seen.push(count);
      return seen.length >= 4;
    },
    30_000,
  );
  assert.equal(command()?.status, 'running', `it still runs, at ${seen} answers`);
  assert(seen.at(-1) < PINGS, 'and has more to print');
  await picture('printing');
  await until('Its result', () => command()?.status === 'complete', 60_000);
  await until('All it printed', async () => (await answers()) === PINGS);
  await picture('printed');
  pass(`its command shows what it prints as it does (${seen.join(', ')} answers), then its result`);

  await until(
    'Both replies',
    () => {
      const { messages } = saved();
      return messages.length === 4 && messages[3].status !== 'running';
    },
    180_000,
  );
  const { messages, title } = saved();
  assert.deepEqual(
    messages.map(({ role, status }) => [role, status]),
    ['user', 'assistant', 'user', 'assistant'].map((role) => [role, 'complete']),
  );
  assert.match(said(messages[1]), /Marimba/);
  assert.match(said(messages[3]), /MARIMBA/);
  const ran = messages[1].blocks.filter(({ tool }) => tool?.category === 'tool');
  assert.deepEqual(
    ran.map(({ tool }) => tool.status),
    ['complete'],
    'its command was recorded',
  );
  assert.deepEqual(steps(messages[3]), ['Alpha running', 'Beta pending']);
  pass('the app recorded both replies, the second sent by itself, with the plan it made');

  await shows('The second answer in the window', /MARIMBA/, 15_000);
  await until('A title', () => saved().title && saved().title !== first.slice(0, 80), 60_000).catch(
    () => console.log(`note - the chat kept its first words as its title: ${title}`),
  );
  await picture('answered');
  pass('the window shows both answers');

  // The chat as 2.0.0 left those of 1.x (reported 2026-12-24): the session it had, and a message
  // whose reply never began, for which the next one would be refused as well.
  process.kill(app);
  await until('The end of the app', () => !running(app));
  const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
  const chat = JSON.parse(readFileSync(join(data, 'chats', list.chats[0].file), 'utf8'));
  const session = join(data, 'native-sessions', `${chat.id}.json`);
  const bound = JSON.parse(readFileSync(session, 'utf8'));
  // Who the chat runs as and where, in the order 2.0.0 wrote it. Every other release sorts it.
  const provider = { provider: 'claude' };
  const account = { connection: chat.settings.connectionId, profile: null, isolated: false };
  const inherited = { inheritedProfile: config };
  const place = {
    ...{ distribution: null, folderDistribution: null },
    ...{ namespace: identifier, location: null },
  };
  const identity = {
    scope: { ...provider, ...account, ...place, ...inherited },
    account: { ...account, ...inherited },
    location: { ...provider, ...place },
  };
  const print = (fields) => namedId('6ba7b812-9dad-11d1-80b4-00c04fd430c8', JSON.stringify(fields));
  const asSaved = (fields) => print(Object.fromEntries(Object.entries(fields).sort()));
  for (const [part, fields] of Object.entries(identity)) {
    assert.equal(bound[part], asSaved(fields), `its ${part} is saved as 1.x saves it`);
    bound[part] = print(fields);
  }
  writeFileSync(session, JSON.stringify(bound));
  const [createdAt, { settings, modelName }] = [new Date().toISOString(), messages[3]];
  const missed = [{ type: 'markdown', text: 'Remember the word Zanzibar as well.' }];
  chat.messages.push(
    { id: randomUUID(), role: 'user', blocks: missed, status: 'complete', createdAt },
    {
      ...{ id: randomUUID(), role: 'assistant', runId: randomUUID(), settings, modelName },
      ...{ blocks: [], status: 'error', error: 'It belongs to a different account.', createdAt },
    },
  );
  writeWorkspace(data, [chat], list.rest);

  const next = windowOf(desktop, await start());
  await until('The window', next.shown);
  await next.activate();
  await next.openChat(chat.title.replace(/[^\w ]/g, '\\$&'));
  await next.press(await next.find('Edit', 'Message'));
  const file = join(home, 'words.txt').replaceAll('\\', '/');
  writeFileSync(file, 'Third word:\nHarmattan\n');
  await next.type(
    'Set the task Alpha, whose id is 1, to completed with TaskUpdate alone, and leave Beta. ' +
      `Run the shell command \`cat "${file}"\` once. Then answer with the two words I gave you in this chat ` +
      'and the third one, which that file holds, and nothing else.',
  );
  await next.click('Button', 'Send');
  await until('The next reply', () => /complete|error/.test(saved().messages[7]?.status), 120_000);
  const reply = saved().messages[7];
  assert.equal(reply.status, 'complete', reply.error);
  for (const word of [/marimba/i, /zanzibar/i, /harmattan/i]) assert.match(said(reply), word);
  await next.picture(join(qa, 'pictures', 'continued.png'));
  const now = JSON.parse(readFileSync(session, 'utf8'));
  assert.equal(now.id, bound.id, 'it went on in its own session');
  for (const [part, fields] of Object.entries(identity)) assert.equal(now[part], asSaved(fields));
  pass('a chat 2.0.0 refused goes on in its session, which hears of the message it missed');
  // Claude Code keeps its tasks for the session, and that call named Alpha alone: a list would tell of both.
  const asked = reply.blocks.map(({ tool }) => tool?.name).filter((name) => /^Task/.test(name));
  assert.deepEqual(asked, ['TaskUpdate']);
  assert.deepEqual(steps(reply), ['Alpha complete', 'Beta pending']);
  pass('a task made before the app started again is ended, and its reply has the whole plan');

  const read = reply.blocks.find(({ tool }) => tool?.commandRun)?.tool.command;
  assert.equal(read, `cat "${file}"`);
  const { version, spent } = reply.timeSpent;
  assert(version === 2 && spent.reading > 0 && !spent.commands, JSON.stringify(spent));
  // The last of them is this reply's.
  const history = async () =>
    (await next.parts('Button', /^Work history/)).filter(({ width }) => width).at(-1);
  await next.press(await until('Its Work history', history));
  const line = await until('The line of its read', async () =>
    (await next.parts('Button', /words\.txt/)).find(({ width }) => width),
  );
  // After what it said the command is for, where it did.
  assert.match(line.name, / …\/home\/words\.txt 1–2\b/);
  await next.picture(join(qa, 'pictures', 'read.png'));
  pass(
    `its command only read a file: "${line.name}", and ${spent.reading} ms of the reply were reading`,
  );

  // Tests are counted as they end, in the color of work, and turn to that of what went well once all are over.
  const TESTS = 14;
  const suite = join(home, 'tide.test.mjs').replaceAll('\\', '/');
  writeFileSync(
    suite,
    `import assert from 'node:assert/strict';
import test from 'node:test';
for (let hour = 0; hour < ${TESTS}; hour++)
  test('hour ' + hour, async () => {
    await new Promise((done) => setTimeout(done, 900));
    assert(hour !== 5, 'it ebbs');
  });
`,
  );
  await next.press(await next.find('Edit', 'Message'));
  await next.type(
    `Run the shell command \`"${process.execPath.replaceAll('\\', '/')}" --test "${suite}"\` once in the foreground. ` +
      'One of its tests fails, which is fine: run nothing else. Then answer with exactly the word Tramontana.',
  );
  await next.click('Button', 'Send');
  const suiteRun = () => saved().messages[9]?.blocks.find(({ tool }) => tool?.commandRun)?.tool;
  /** What the window tells of them: `7 passed`, and where that stands. */
  const counted = async () =>
    (await next.parts(/./, /^\d+ passed$/)).filter(({ width }) => width).at(-1);
  /** The color of a square, whose last row stands right above that line. */
  const square = async () => {
    const { x, y, height } = await counted();
    const [color] = await next.colors([[Math.round(x + 6), Math.round(y - height * 0.55)]]);
    return color;
  };
  const came = [];
  await until(
    'Tests that come in',
    async () => {
      const count = Number.parseInt((await counted())?.name ?? '0', 10);
      if (suiteRun()?.status === 'running' && count > (came.at(-1) ?? 0)) came.push(count);
      return came.length >= 3;
    },
    90_000,
  );
  assert.equal(suiteRun()?.status, 'running', `they still run, at ${came} passed`);
  const atWork = await square();
  await next.picture(join(qa, 'pictures', 'testing.png'));
  await until('The end of the tests', () => suiteRun() && suiteRun().status !== 'running', 60_000);
  await until('All of them', async () => (await counted())?.name === `${TESTS - 1} passed`);
  assert((await next.parts(/./, '1 failed')).some(({ width }) => width));
  await next.picture(join(qa, 'pictures', 'tested.png'));
  const over = await square();
  assert.notEqual(atWork, over, 'they have another color once they are over');
  pass(
    `its tests came in one by one (${came} passed), #${atWork} while they ran and #${over} since`,
  );
} finally {
  close();
  await leaveHome(home);
}
