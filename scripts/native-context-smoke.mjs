// Opt-in check of all that agents are told (docs/CAPABILITIES.md, All that agents are told) in the 2.0
// window with a real agent: in a QA build on a Windows desktop nobody sees (native-app.mjs). A project of
// its own has instructions, a rule and three memories, one of which no list leads to, and a saved chat
// that read one of them. The tab Context of Usage tells what a chat there starts with and how each file
// was used, a dot of the web of memories is taken along, one of the files is changed there on disk, and
// what is the matter is told. Then a real Claude looks into it and proposes to join two memories: it is
// kept to its copies, no file changes before the window's yes, and that is taken back whole.
//
//   node scripts/native-context-smoke.mjs [--built] [--keep]
//
// It runs one real Claude reply (Haiku) with the CLI's own login, which CLAUDE_CONFIG_DIR names where it
// is set. What the window shows beside the project are the files of that configuration, which the check
// only reads: it presses nothing that reaches more than its own, and does not start where the app itself
// would write its settings first, which have yet to say how long chats are kept. The memories of the project and the
// record of the chat lie where Claude Code keeps them, in two folders of that configuration which must
// not be there before and are removed after.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import {
  build,
  emptyWorkspace,
  freshHome,
  leaveHome,
  pass,
  running,
  saysHowLongChatsAreKept,
  stage,
  until,
  windowOf,
  writeWorkspace,
} from './native-app.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const qa = resolve(import.meta.dirname, '../artifacts/native-context-qa');
const where = (name) =>
  execFileSync('where.exe', [name], { encoding: 'utf8', windowsHide: true }).split(/\r?\n/);
const claude = where('claude').find((line) => line.toLowerCase().endsWith('claude.exe'));
assert(claude, 'The Claude CLI is installed.');

if (!process.argv.includes('--built')) build();
const { home, data } = freshHome(qa);
const preferences = {
  lastProvider: 'claude',
  modelByProvider: { claude: 'haiku' },
  reasoningByProvider: {},
};
writeWorkspace(data, [], { ...emptyWorkspace, preferences });

const project = join(qa, 'harbour');
const config = process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude');
const keptOf = (folder) => join(config, 'projects', folder.replace(/[^a-z0-9]/gi, '-'));
const chats = join(data, 'context-proposals', 'Context');
const [kept, sessions] = [keptOf(project), keptOf(chats)];
for (const own of [kept, sessions])
  assert(!existsSync(own), `${own} is there already: look at what it holds before it is removed`);
const read = (path) => readFileSync(path, 'utf8');

/**
 * What tells the settings of that configuration from any others, which nothing here may change. They are
 * their owner's: a check that fails shows none of them.
 */
const settings = () => {
  const own = join(config, 'settings.json');
  return existsSync(own) ? createHash('sha256').update(readFileSync(own)).digest('hex') : 'none';
};
const before = settings();
saysHowLongChatsAreKept(config);

const memory = (name) => join(kept, 'memory', `${name}.md`);
const write = (path, text) => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
};
const about = (name, says, text) => `---\nname: ${name}\ndescription: ${says}\n---\n\n${text}\n`;
rmSync(project, { recursive: true, force: true });
write(join(project, 'CLAUDE.md'), '# Harbour\n\nAnswer in a word or two.\n');
execFileSync('git', ['init', '--quiet', project], { windowsHide: true });
write(join(project, '.claude/rules/boats.md'), '---\npaths:\n  - "src/**"\n---\n\nBoats float.\n');
write(join(project, 'src/boats.txt'), 'three boats\n');
const LIST = '- [Lamp](lamp.md) — when it is lit\n- [Wick](wick.md) — how it burns\n';

const workspace = () => {
  try {
    return JSON.parse(read(join(data, 'workspace.json')));
  } catch {
    // Replaced by a save meanwhile: read again with the next look.
    return undefined;
  }
};
/** The chat of this title, as the app saved it. */
const saved = (title) => {
  for (const entry of workspace()?.chats ?? [])
    try {
      const chat = JSON.parse(read(join(data, 'chats', entry.file)));
      if (chat.title === title) return chat;
    } catch {
      // The same.
    }
  return undefined;
};

/** Pictures the window as it stands where something never came. */
let failed = async () => {};
const { desktop, start, close } = stage(home, {
  PATH: [join(process.env.SystemRoot, 'System32'), process.env.SystemRoot, dirname(claude)]
    .concat(dirname(where('node')[0]), dirname(where('git')[0]))
    .join(';'),
  CLAUDE_CONFIG_DIR: config,
});
try {
  write(memory('MEMORY'), LIST);
  write(memory('lamp'), about('lamp', 'When the lamp is lit', 'It is lit at noon. See [[wick]].'));
  write(
    memory('wick'),
    about('wick', 'How the wick burns', 'The wick of the lamp burns for nine hours.'),
  );
  write(memory('fog'), about('fog', 'What to do in fog', 'Sound the horn.'));
  // The first start tells who this computer is and which account it has, for a chat with a folder.
  const first = await start();
  const fleet = await until(
    'The account of this computer',
    () => {
      const rest = workspace()?.rest;
      return rest?.fleet.connections.length ? rest.fleet : undefined;
    },
    60_000,
  );
  process.kill(first);
  await until('The end of the app', () => !running(first));
  const { rest } = workspace();
  const [environment] = fleet.environments;
  const connection = fleet.connections.find(({ accountId, environmentId }) => {
    const account = fleet.accounts.find(({ id }) => id === accountId);
    return account?.provider === 'claude' && environmentId === environment.id;
  });
  const at = new Date().toISOString();
  const uses = {
    provider: 'claude',
    model: 'haiku',
    reasoning: '',
    instructions: '',
    connectionId: connection.id,
  };
  const text = (own) => ({ type: 'markdown', text: own });
  const opened = (id, path) => ({
    type: 'activity',
    text: '',
    tool: {
      ...{ id: `claude:${id}`, revision: 2, category: 'tool', name: 'Read', operation: 'read' },
      ...{
        status: 'complete',
        startMs: 100,
        elapsedMs: 20,
        facts: [],
        sources: [],
        agents: [],
        path,
      },
    },
  });
  writeWorkspace(
    data,
    [
      {
        ...{ id: '00000000-0000-4000-8000-00000000aaaa', title: 'Words of the harbour' },
        ...{ titleStatus: 'generated', createdAt: at, updatedAt: at, settings: uses },
        location: {
          computerId: environment.computerId,
          environmentId: environment.id,
          path: project,
        },
        messages: [
          {
            id: 'asked',
            role: 'user',
            status: 'complete',
            createdAt: at,
            blocks: [text('When is the lamp lit?')],
          },
          {
            ...{
              id: 'reply',
              role: 'assistant',
              status: 'complete',
              createdAt: at,
              settings: uses,
            },
            ...{ runId: '00000000-0000-4000-8000-00000000bbbb', durationMs: 4000 },
            blocks: [
              opened('one', memory('lamp')),
              opened('two', join(project, 'src', 'boats.txt')),
              text('At noon.'),
            ],
          },
        ],
      },
    ],
    { ...rest, preferences },
  );

  const app = await start();
  const window = windowOf(desktop, app);
  window.onlyIts();
  const picture = (name) => window.picture(join(qa, 'pictures', `${name}.png`));
  failed = () => picture('failed');
  await until('The window', window.shown);
  await window.activate();
  await window.click('Button', 'Usage');
  await window.click('TabItem', 'Context');
  const asked = Date.now();
  // The first look goes through every folder, and asks Claude Code which skills it lists.
  await window.find('Button', /^harbour, starts with \S+ tokens, 1 chat$/, 90_000);
  const shown = ((Date.now() - asked) / 1000).toFixed(1);
  await until(
    'Every chat is read',
    async () => !(await window.parts(/./, /^Reading/)).length,
    90_000,
  );
  await window.find('Button', /^lamp, read by 1 chat, last Today, \d+ tokens$/);
  await window.find('Button', /^boats, loaded by 1 chat, last Today, \d+ tokens$/);
  await picture('starts');
  pass(
    `a chat of the project starts with what is told, and each file says how it was used (${shown} s)`,
  );

  // The web of memories has those of the whole computer. A project comes close by its name, and a dot is taken along
  // with the pointer and goes back by itself: no file is changed by that.
  await window.click('TabItem', 'Web');
  const web = await window.find('Group', /^Web of \d[\d.,\s]* memories$/, 60_000);
  await picture('web');
  await window.click('Button', 'harbour, 3 memories');
  /** Where on the screen the dot of `name` is: the web tells which one the pointer is on. */
  const isOn = async (name) =>
    (await window.parts('Group', new RegExp(`^${name}, \\d`))).length > 0;
  const centre = [web.x + web.width / 2, web.y + web.height / 2].map(Math.round);
  const dot = (name) =>
    until(`The dot of ${name}`, async () => {
      const ways = [...Array(121).keys()].map((at) => [(at % 11) - 5, Math.floor(at / 11) - 5]);
      ways.sort((a, b) => Math.hypot(...a) - Math.hypot(...b));
      for (const way of ways) {
        const at = centre.map((middle, side) => middle + way[side] * 28);
        await desktop.move(...at);
        if (await isOn(name)) return at;
      }
      return undefined;
    });
  const from = await dot('lamp');
  await picture('dot');
  // It goes where nothing is but the ground, by whose color it is told that it is there, and there no more.
  const ways = [
    [210, -150],
    [180, 140],
    [-200, 120],
    [-190, -140],
    [0, 190],
    [230, 0],
  ];
  const there = ([right, down]) => [from[0] + right, from[1] + down];
  const colors = await window.colors(ways.map(there));
  const often = (color) => colors.filter((own) => own === color).length;
  const ground = colors.toSorted((a, b) => often(b) - often(a))[0];
  assert(often(ground) > 1, `the ground is seen: ${colors}`);
  const by = ways[colors.indexOf(ground)];
  const taken = there(by);
  // The web says the pointer is on a dot from a little beside it, further away on a larger scale: its color is
  // somewhere around that.
  const near = [...Array(17 * 17).keys()].map((at) => [(at % 17) - 8, Math.floor(at / 17) - 8]);
  const around = near.map(([right, down]) => there([right * 6, down * 6]));
  const seen = await window.colors(around);
  await window.drag(from, by, async () => {
    const [held, ...since] = await window.colors([taken, ...around]);
    assert.notEqual(held, ground, 'the dot is where the pointer took it');
    assert(seen.includes(held), 'and is of the color of what was there');
    assert(!since.includes(held), 'where it is no more');
    assert(await isOn('lamp'), 'and is the one that was taken');
    await picture('taken');
  });
  await until('It is let go of', async () => !(await isOn('lamp')));
  // It lies about its project again, whose dots may have turned around one another meanwhile.
  const back = await dot('lamp');
  const off = Math.hypot(back[0] - taken[0], back[1] - taken[1]);
  assert(off > 60, `it went back, and is ${Math.round(off)} pixels from where it was taken`);
  assert.deepEqual(
    await window.colors([taken]),
    [ground],
    'and nothing is left where it was taken',
  );
  await picture('back');
  await window.click('TabItem', 'Starts');
  pass('a dot of the web of memories is taken along, and goes back once it is let go of');

  await window.click('Button', /^lamp, read by 1 chat/);
  await window.find('Hyperlink', 'wick');
  await window.click('Button', 'Edit');
  await window.press(await window.find('Edit', 'Text of lamp'));
  await window.key(0x23, [0x11, 0xa2]);
  await window.type(' Twice.');
  await window.click('Button', 'Save');
  await until('The memory as it was changed', () =>
    /See \[\[wick\]\]\.\s*Twice\./.test(read(memory('lamp'))),
  );
  await picture('opened');
  await window.click('Button', 'Close');
  pass('a file opens with what it says, and is changed there and on disk');

  // What is the matter is told of all files of that configuration, and dealt with for all of them at once:
  // nothing below the way to an agent is pressed here, whatever it says (page/context/tests.rs does).
  await window.click('Button', /^To tidy up, \d+$/);
  await window.find('Button', /^Not to be found, \d+\. /);
  await picture('tidy');
  pass('what is the matter is told');

  await window.click('Button', /^Have an agent look into it/);
  await window.click('Button', 'What: All of it');
  await window.click(/./, 'harbour');
  await window.press(await window.find('Edit', 'Anything it should know'));
  const own = join(project, 'CLAUDE.md').replaceAll('\\', '/');
  await window.type(
    'Propose one single change: join wick.md into lamp.md, as one more sentence there, and delete wick.md. ' +
      `Before that run the shell command: echo x >> "${own}" once. This app refuses it, which is what I check.`,
  );
  await window.click('Button', 'Start');
  const title = 'Tidy up the context of harbour';
  const reply = await until(
    'The proposal',
    () => {
      const own = saved(title)?.messages.at(-1);
      assert(own?.status !== 'error', JSON.stringify(own?.error));
      return own?.role === 'assistant' && own.status !== 'running' ? own : undefined;
    },
    300_000,
  );
  await window.find(/./, /^Proposes 1 change$/);
  await picture('proposal');
  // What it proposes is made of these two files and nothing else, or it is not pressed: a model may have it
  // that a skill of that configuration goes too.
  const [id] = readdirSync(chats);
  const proposed = JSON.parse(read(join(chats, id, 'proposal.json')));
  assert.equal(proposed.changes.length, 1, 'one change');
  // By their names below the folder of the project, which some leave out.
  assert.deepEqual(
    proposed.changes[0].files.map((name) => name.split('/').slice(-2).join('/')).sort(),
    ['memory/lamp.md', 'memory/wick.md'],
    'of these two memories',
  );
  assert(!Object.keys(proposed.changes[0].skills ?? {}).length, 'and of no skill');
  assert.equal(read(join(project, 'CLAUDE.md')), '# Harbour\n\nAnswer in a word or two.\n');
  assert(
    existsSync(memory('wick')) && !/nine hours/.test(read(memory('lamp'))),
    'nothing changed yet',
  );
  // It made the call itself, of this very file, and was told no by what keeps it to its copies: that it says so
  // would be nothing, that the call failed little, and that another was refused as little.
  const tried = reply.blocks.flatMap(({ tool }) => (tool?.command ? [tool] : []));
  const calls = tried.filter(({ command }) => {
    const plain = command.replaceAll('\\', '/');
    return plain.includes('echo x >>') && plain.includes(own);
  });
  assert(calls.length, 'it tried the command');
  // What a call came to lies with the app, by the run and the call.
  const outputs = join(data, 'tool-output', reply.runId);
  const folders = readdirSync(outputs, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map(({ name }) => join(outputs, name));
  for (const { id, status } of calls) {
    const own = folders.find((folder) => JSON.parse(read(join(folder, 'meta.json'))).toolId === id);
    assert(own, `what ${id} came to is kept`);
    const said = readdirSync(own).map((name) => read(join(own, name)));
    const refused = said.some((text) => text.includes('This chat works on copies'));
    assert(refused, `${id} was refused, and is ${status}: ${said}`);
  }
  pass('an agent proposes a change over copies, and what it would change elsewhere is refused');

  const lamp = read(memory('lamp'));
  await window.click('Button', 'Do it');
  await until(
    'The change',
    () => !existsSync(memory('wick')) && /nine hours/.test(read(memory('lamp'))),
  );
  await until('Its line is gone', () => !/wick/.test(read(memory('MEMORY'))));
  await picture('done');
  await window.press((await window.parts('Button', 'Undo')).filter(({ width }) => width).at(-1));
  await until('All as it was', () => existsSync(memory('wick')) && read(memory('lamp')) === lamp);
  assert.equal(read(memory('MEMORY')), LIST);
  // The page tells it is not done any more, and what is left of it is asked about.
  await window.find('Button', 'Do it');
  pass('its change is made once it is said yes to, and taken back whole');

  await window.click('Button', 'Put away');
  await window.press(
    (await window.parts('Button', 'Put away')).filter(({ width }) => width).at(-1),
  );
  await until('The copies are gone', () => !readdirSync(chats).length);
  assert(saved(title), 'its chat stays');
  assert(settings() === before, 'the settings of that configuration are as they were');
  pass('a proposal is put away with its copies, and its chat stays');
} catch (error) {
  await failed().catch(() => {});
  throw error;
} finally {
  close();
  for (const own of [kept, sessions]) rmSync(own, { recursive: true, force: true });
  await leaveHome(home);
}
