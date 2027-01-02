// Opt-in check of the page of a sub-agent (docs/promises/replies.md, Sub-agents) in the 2.0
// window with a real agent: in a QA build on a Windows desktop nobody sees (native-app.mjs), a Claude chat starts a
// sub-agent that works in the background. Its row leads to its page, what is written there reaches it as it works, the
// agent that waits for it knows before it reports, and its report shows that. Once it is over the same box writes to the
// agent of its chat, which wakes it, and it answers.
// Woken for more work it is ended by the button of its box, and its chat goes on.
//
//   node scripts/native-sub-agents-smoke.mjs [--built] [--keep]
//
// It runs one chat of some short real Claude replies (Haiku) with the CLI's own login, which CLAUDE_CONFIG_DIR names
// where it is set, as native-reply-smoke.mjs does. All else is the check's own.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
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
import { savedChat } from './saved-files.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const qa = resolve(import.meta.dirname, '../artifacts/native-sub-agents-qa');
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

/** The chat as the app saved it last. */
function saved() {
  try {
    const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
    return savedChat(data, list.chats[0]);
  } catch {
    // Replaced by a save meanwhile, or yet to be saved: read again with the next look.
    return { messages: [] };
  }
}
/** What the replies of the chat record of its sub-agent, one for each time it was at work. */
const records = () =>
  saved()
    .messages.flatMap(({ blocks }) => blocks)
    .flatMap(({ tool }) => tool?.agents ?? []);
const rests = () => {
  const replies = saved().messages.filter(({ role }) => role === 'assistant');
  assert(
    replies.every(({ status }) => status !== 'error'),
    JSON.stringify(replies.at(-1)),
  );
  return replies.length > 0 && replies.every(({ status }) => status !== 'running');
};

/** What the CLI of the chat keeps of its session. */
const session = () => {
  const projects = join(config, 'projects');
  const folder = readdirSync(projects).find((name) =>
    name.includes(saved().id?.slice(0, 8) ?? '/'),
  );
  const files = folder ? readdirSync(join(projects, folder)) : [];
  const lines = files.filter((name) => name.endsWith('.jsonl'));
  return lines.map((name) => readFileSync(join(projects, folder, name), 'utf8')).join('\n');
};

const NAME = 'Gaps in the wind';
const wait = 'node -e "setTimeout(() => {}, 5000)"';
const task =
  `Run the command ${wait} with Bash seven times: one call after another, never two at once and never in the background. ` +
  'Then report in one line every name of a fruit the user told you while you worked, or the word none. Use no other tool.';

const { desktop, start, close } = stage(home, {
  PATH: [
    dirname(process.execPath),
    join(process.env.SystemRoot, 'System32'),
    process.env.SystemRoot,
    dirname(claude),
  ].join(';'),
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
  /** That the window tells this, which it does once it shows. */
  const reads = (text, timeout) =>
    until(
      `“${text}”`,
      async () => (await window.parts(/./)).some((part) => part.name?.includes(text)),
      timeout,
    );
  await until('The window', window.shown);
  await window.activate();
  await write(
    `Use the Agent tool once, with description "${NAME}", subagent_type "general-purpose", model "haiku", ` +
      `run_in_background true and exactly this prompt: ${task} ` +
      'Once it runs answer with exactly the word Started, and when it reports repeat its report and nothing else.',
  );
  await until('Its record', () => records()[0]?.agentId, 90_000);
  await window.press(await window.find('Button', NAME));
  await reads('Sub-agent of ', 10_000);
  await reads('Task from ', 10_000);
  await picture('at-work');
  pass('its row leads to its page, which says whose it is and what it was asked');

  await write('The fruit is Papaya.');
  await until('What it was told', () => records()[0]?.told?.[0], 10_000);
  await picture('told');
  const read = await until(
    'That it read that',
    () => records()[0].told[0].after !== undefined,
    60_000,
  );
  assert(read);
  assert.equal(records()[0].told[0].text, 'The fruit is Papaya.');
  await reads('The fruit is Papaya.');
  await picture('read');
  pass('what was written to it reached it as it worked');
  await until('That its agent knows', () =>
    session().includes('This is from Agent Studio, the app'),
  );
  assert.equal(records()[0].status, 'running');
  pass('the agent that waits for it knows of that before it reports');

  await until('Its report', () => records()[0].status === 'complete', 180_000);
  assert.match(records()[0].result, /Papaya/i);
  await until('The end of the replies', rests, 120_000);
  await reads(`To ${saved().title}`);
  await picture('over');
  pass('its report has what it was told, and its box leads to its chat from then on');

  await write('Which fruit was it? Report that word and nothing else.');
  const asked = await until(
    'The message in its chat',
    () => saved().messages.find(({ about }) => about),
    10_000,
  );
  assert.deepEqual(asked.about, {
    id: records()[0].id,
    name: NAME,
    agentId: records()[0].agentId,
  });
  const woken = await until('That it was woken', () => records()[1], 120_000);
  assert.equal(woken.id, records()[0].id);
  await until('Its answer', () => records()[1].status === 'complete', 120_000);
  assert.match(records()[1].result, /Papaya/i);
  await until('The end of the replies', rests, 120_000);
  await reads(`From ${saved().title}`);
  await reads('Which fruit was it?');
  await picture('woken');
  pass('the agent of its chat passed a message on, and it answered on its page');

  await window.click('Button', /^Sub-agent of /);
  await reads(`About ${NAME}`);
  // What its agent did for that is in the work of its reply, which is folded once that ended.
  const about = await window.find('Button', `About ${NAME}`);
  const work = await window.parts('Button', /^Work history/);
  await window.press(work.find(({ y, width }) => width && y > about.y));
  await reads(`To ${NAME}`);
  await picture('its-chat');
  pass('its chat says what is about it, and what was written to it');

  await window.click('Button', `About ${NAME}`);
  await reads('Sub-agent of ');
  await write(
    `Run the command ${wait} ten more times, one after another, and report the word Done.`,
  );
  await until(
    'That it works again',
    () => records().at(-1).status === 'running' && records().length > 2,
    120_000,
  );
  await window.find('Button', 'Stop', 60_000);
  // The first half second is that of the second click of a double click on Send.
  await sleep(1_000);
  await window.click('Button', 'Stop');
  await until('Its end', () => records().at(-1).status === 'cancelled', 30_000);
  await picture('stopped');
  await until('The end of the replies', rests, 120_000);
  pass('the button of its box ended it, and its chat went on');
} finally {
  close();
  await leaveHome(home);
}
