// Opt-in check of the skills and memories of a reply (docs/CAPABILITIES.md, What a reply knew) in the 2.0
// window with a real agent: in a QA build on a Windows desktop nobody sees (native-app.mjs), a Claude
// chat works in a project of its own with instructions, a rule, a skill and three memories. Its message
// names the skill, one of its commands writes a memory, and it opens another. The app records what its
// model was given, what the command wrote and the skill, the line under the reply names them, and the
// Memory tab lists them. There one memory is changed, forgotten and brought back, on disk.
//
//   node scripts/native-memory-smoke.mjs [--built] [--keep]
//
// It runs two short real Claude replies (Haiku) with the CLI's own login, which CLAUDE_CONFIG_DIR names
// where it is set. The memories lie where Claude Code keeps those of that project, in a folder of that
// configuration which must not be there before and is removed after. All else is the check's own.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import {
  build,
  emptyWorkspace,
  freshHome,
  leaveHome,
  pass,
  running,
  stage,
  until,
  windowOf,
  writeWorkspace,
} from './native-app.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const qa = resolve(import.meta.dirname, '../artifacts/native-memory-qa');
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

// The project, and its memories where its Claude keeps them.
const project = join(qa, 'project');
const config = process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude');
const kept = join(config, 'projects', project.replace(/[^a-z0-9]/gi, '-'));
assert(!existsSync(kept), `${kept} is there already: look at what it holds before it is removed`);
const memory = (name) => join(kept, 'memory', `${name}.md`);
const write = (path, text) => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
};
const about = (name, says, text) =>
  `---\nname: ${name}\ndescription: ${says}\n---\n\n${text}\n`;
rmSync(project, { recursive: true, force: true });
write(join(project, 'CLAUDE.md'), '# Harbour\n\nAnswer in a word or two.\n');
// A repository of its own, or Claude Code would keep its memories with those of the one around it.
execFileSync('git', ['init', '--quiet', project], { windowsHide: true });
write(join(project, '.claude/rules/boats.md'), '---\npaths:\n  - "src/**"\n---\n\nBoats float.\n');
write(
  join(project, '.claude/skills/harbour/SKILL.md'),
  about('harbour', 'Names the harbour', 'The harbour is called Farol Velho.'),
);
write(join(project, 'src/boats.txt'), 'three boats\n');
write(
  join(project, 'note.mjs'),
  `import { readFileSync, writeFileSync } from 'node:fs';\n` +
    `const file = ${JSON.stringify(join(kept, 'memory'))} + '/' + process.argv[2];\n` +
    `writeFileSync(file, readFileSync(file, 'utf8').replace('at noon', 'at night'));\n`,
);
write(memory('MEMORY'), '- [Lamp](lamp.md) — when it is lit\n- [Fog](fog.md) — what to do\n');
write(memory('lamp'), about('lamp', 'When the lamp is lit', 'It is lit at noon.'));
write(memory('fog'), about('fog', 'What to do in fog', 'Sound the horn. See [[lamp]].'));

/** The one chat, as the app saved it. */
function saved() {
  try {
    const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
    const [entry] = list.chats;
    const chat = entry && JSON.parse(readFileSync(join(data, 'chats', entry.file), 'utf8'));
    return { rest: list.rest, chat };
  } catch {
    // Replaced by a save meanwhile: read again with the next look.
    return {};
  }
}
const ended = (at, timeout = 180_000) =>
  until(
    `The end of reply ${at}`,
    () => {
      const reply = saved().chat?.messages[at * 2 - 1];
      assert(reply?.status !== 'error', JSON.stringify(reply?.error));
      return reply && reply.status !== 'running' ? reply : undefined;
    },
    timeout,
  );
const names = (files) => files.map(({ path }) => path.split(/[\\/]/).at(-1));

/** Pictures the window as it stands where something never came. */
let failed = async () => {};
const { desktop, start, close } = stage(home, {
  PATH: [join(process.env.SystemRoot, 'System32'), process.env.SystemRoot, dirname(claude)]
    .concat(dirname(where('node')[0]))
    .join(';'),
  CLAUDE_CONFIG_DIR: config,
});
try {
  // The first start tells who this computer is and which account it has, for a chat with a folder.
  const first = await start();
  const fleet = await until(
    'The account of this computer',
    () => {
      const { rest } = saved();
      return rest?.fleet.connections.length ? rest.fleet : undefined;
    },
    60_000,
  );
  process.kill(first);
  await until('The end of the app', () => !running(first));
  const { rest } = saved();
  const [environment] = fleet.environments;
  const connection = fleet.connections.find(({ accountId, environmentId }) => {
    const account = fleet.accounts.find(({ id }) => id === accountId);
    return account?.provider === 'claude' && environmentId === environment.id;
  });
  const at = new Date().toISOString();
  const settings = { provider: 'claude', model: 'haiku', reasoning: '', instructions: '' };
  writeWorkspace(
    data,
    [
      {
        ...{ id: '00000000-0000-4000-8000-00000000aaaa', title: 'Words of the harbour' },
        ...{ titleStatus: 'generated', messages: [], createdAt: at, updatedAt: at },
        settings: { ...settings, connectionId: connection.id },
        location: {
          computerId: environment.computerId,
          environmentId: environment.id,
          path: project,
        },
      },
    ],
    { ...rest, preferences },
  );

  const app = await start();
  const window = windowOf(desktop, app);
  const picture = (name) => window.picture(join(qa, 'pictures', `${name}.png`));
  failed = () => picture('failed');
  const says = async (text) => {
    await window.press(await window.find('Edit', 'Message'));
    await window.type(text);
    await window.click('Button', 'Send');
  };
  await until('The window', window.shown);
  await window.activate();
  await window.openChat('Words of the harbour');
  await says(
    '/harbour Read src/boats.txt with the Read tool. Then run the shell command `node note.mjs lamp.md` ' +
      `once. Then read "${memory('fog')}" with the Read tool. Answer with the name of the harbour alone.`,
  );
  const reply = await ended(1);
  await picture('answered');
  const record = reply.memory;
  assert(record, 'the reply records what it knew');
  const began = record.given.filter(({ by }) => !by);
  assert(names(began).includes('CLAUDE.md') && names(began).includes('MEMORY.md'), names(began));
  const list = began.find(({ path }) => path.endsWith('MEMORY.md'));
  assert(list.kind === 'AutoMem' && list.tokens > 0, JSON.stringify(list));
  const came = record.given.filter(({ by }) => by);
  assert.deepEqual(names(came), ['boats.md']);
  assert.match(came[0].by, /boats\.txt$/);
  pass(`its model was given ${names(record.given).join(', ')}, the last with src/boats.txt`);
  assert.deepEqual(record.named, [{ name: 'harbour' }]);
  assert.match(JSON.stringify(reply.blocks), /Farol Velho/);
  pass('the skill its message named is recorded');
  assert.deepEqual(names(record.wrote.map(({ file }) => file)), ['lamp.md']);
  const [{ lines }] = record.wrote[0].file.hunks;
  assert(
    lines.includes('-It is lit at noon.') && lines.includes('+It is lit at night.'),
    `${lines}`,
  );
  pass('what a command wrote in a memory is recorded with its lines');

  // The line under the reply, and what it opens.
  await window.find('Button', /^harbour$/);
  await window.find('Button', /^lamp \+1 −1$/);
  await window.click('Button', /^1 memory read$/);
  await window.find('Button', /^fog, What to do in fog$/);
  await window.find('Button', /^harbour, Names the harbour$/);
  await picture('memory');
  pass('the line under the reply names them, and the Memory tab lists them with what each is about');
  await window.click('Button', /^fog, What to do in fog$/);
  await window.find('Hyperlink', 'lamp');
  await picture('opened');
  await window.click('Button', 'Edit');
  await window.press(await window.find('Edit', 'Text of fog'));
  await window.key(0x23, [0x11, 0xa2]);
  await window.type(' Then wait.');
  await window.click('Button', 'Save');
  await until('The memory as it was changed', () =>
    /Sound the horn\. See \[\[lamp\]\]\.\s*Then wait\./.test(readFileSync(memory('fog'), 'utf8')),
  );
  pass('a memory is changed in the window and on disk');
  const was = readFileSync(memory('fog'), 'utf8');
  await window.click('Button', 'Forget');
  await window.find('Button', 'Cancel');
  await window.press((await window.parts('Button', 'Forget')).filter(({ width }) => width).at(-1));
  await until('The end of the memory', () => !existsSync(memory('fog')));
  assert.equal(readFileSync(memory('MEMORY'), 'utf8'), '- [Lamp](lamp.md) — when it is lit\n');
  await window.click('Button', 'Undo');
  await until('The memory again', () => existsSync(memory('fog')));
  assert.equal(readFileSync(memory('fog'), 'utf8'), was);
  await until('Its line in the list', () => /fog\.md/.test(readFileSync(memory('MEMORY'), 'utf8')));
  pass('one is forgotten with its line in the list, and brought back with it');

  // What came by the way stays in the context of the next reply, which its own record says nothing of.
  await says(
    'Use the Skill tool once to load the skill harbour. Then use the Edit tool on ' +
      `"${memory('lamp')}" to write "at dusk" for "at night", reading it first. Then answer Done.`,
  );
  const next = await ended(2);
  assert(!next.memory.given.some(({ by }) => by), JSON.stringify(next.memory.given));
  await window.find('Button', /^lamp \+\d+ −\d+$/);
  await until('What the second reply knew', async () =>
    (await window.parts('Button', /^harbour$/)).filter(({ width }) => width).length === 2,
  );
  await window.click('TabItem', /^Memory/);
  await until('The rule that stays', async () => (await window.parts(/./, 'boats.md')).length > 0);
  await picture('second');
  pass('a second reply has the skill it called and the memory it edited, and the rule still counts');
} catch (error) {
  await failed().catch(() => {});
  throw error;
} finally {
  close();
  rmSync(kept, { recursive: true, force: true });
  await leaveHome(home);
}
