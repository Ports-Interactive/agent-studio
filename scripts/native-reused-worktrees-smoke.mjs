// Opt-in check of worktrees that chats have by turns, and of the clean-up (docs/promises/worktrees.md)
// in the 2.0 window, with a real agent and a real repository that has a remote: a project's worktrees are reused
// once that is turned on in Settings; a chat builds in one and leaves notes there; once it is in History the next
// chat begins in that worktree, with what was built and without the notes; the first one goes on in another, with
// its session, its branch and its notes, where a call that names the one of before is refused; a free one is taken
// for a new chat from its menu; and the worktree of a finished chat goes as its user cleans up, and is there again
// for that chat's next message. In a QA build on a Windows desktop nobody sees (native-app.mjs).
//
//   node scripts/native-reused-worktrees-smoke.mjs [--built] [--keep]
//
// It runs a few short real Claude replies (Haiku) with the CLI's own login, which CLAUDE_CONFIG_DIR names
// where it is set, as native-reply-smoke.mjs does. All else is the check's own.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import {
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { homedir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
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
// Git for Windows takes no worktree whose path is longer than 215 letters.
const qa = resolve(import.meta.dirname, '../artifacts/reuse-qa');
// Nobody waits for that, and git is asked some forty things on the way: on a full computer it takes half a minute.
const GIVES_BACK = 180_000;
const where = (program) =>
  execFileSync('where.exe', [program], { encoding: 'utf8', windowsHide: true }).split(/\r?\n/);
const claude = where('claude').find((line) => line.toLowerCase().endsWith('claude.exe'));
assert(claude, 'The Claude CLI is installed.');
const installed = where('git').find((line) => /\\cmd\\git\.exe$/i.test(line));
assert(installed, 'Git for Windows is installed.');

if (!process.argv.includes('--built')) build();
const { home, data } = freshHome(qa);

const project = join(qa, 'harbour');
const remote = join(qa, 'harbour.git');
for (const folder of [project, remote]) rmSync(folder, { recursive: true, force: true });
mkdirSync(join(project, 'src'), { recursive: true });
const run = (...args) => execFileSync('git', args, { encoding: 'utf8', windowsHide: true }).trim();
const git = (...args) => run('-C', project, ...args);
run('init', '--quiet', '--bare', '--initial-branch', 'main', remote);
run('init', '--quiet', '--initial-branch', 'main', project);
git('config', 'user.name', 'QA');
git('config', 'user.email', 'qa@localhost');
writeFileSync(join(project, 'src/boats.txt'), 'three boats\n');
writeFileSync(join(project, '.gitignore'), 'build/\nnotes/\n');
// By which the app knows what `build` is.
writeFileSync(join(project, 'CMakeLists.txt'), 'project(harbour)\n');
git('add', '--all');
git('commit', '--quiet', '--message', 'first');
git('remote', 'add', 'origin', remote);
git('push', '--quiet', '--set-upstream', 'origin', 'main');

/** The chats, the newest first, as the app saved them, and what it holds beside them. */
function saved() {
  try {
    const list = JSON.parse(readFileSync(join(data, 'workspace.json'), 'utf8'));
    const chats = list.chats.map((entry) =>
      JSON.parse(readFileSync(join(data, 'chats', entry.file), 'utf8')),
    );
    chats.sort((a, b) => b.createdAt.localeCompare(a.createdAt));
    return { rest: list.rest, chats };
  } catch {
    // Replaced by a save meanwhile: read again with the next look.
    return { chats: [] };
  }
}
const read = (file) => {
  try {
    return JSON.parse(readFileSync(file, 'utf8'));
  } catch {
    return undefined;
  }
};
/** This computer's record of a chat's worktree: `root` is the chat's own folder, `at` the worktree it has. */
const record = (id) => read(join(data, 'chat-worktrees', `${id}.json`));
/** The worktrees chats have by turns, by their numbers. */
const slots = () => {
  const folder = join(data, 'worktree-slots');
  const files = existsSync(folder) ? readdirSync(folder) : [];
  const all = files.map((file) => read(join(folder, file))).filter(Boolean);
  return Object.fromEntries(all.map((slot) => [basename(slot.root), slot]));
};
const said = (message) =>
  message.blocks
    .filter((block) => block.type === 'markdown')
    .map((block) => block.text)
    .join('\n');
/** The same with its paths written one way: the agent says them as Windows does, or as Git Bash. */
const paths = (message) => said(message).replace(/\\+/g, '/');
const asked = (text) =>
  saved().chats.find((chat) => said(chat.messages[0] ?? { blocks: [] }) === text);
const text = (...path) => readFileSync(join(...path), 'utf8').trim();
/** Whether the chat's own folder leads to the worktree it has. */
const leads = ({ root, at }) =>
  lstatSync(root).isSymbolicLink() && realpathSync(root) === realpathSync(at);

/** Pictures the window as it stands where something never came. */
let failed = async () => {};
const { desktop, start, close } = stage(home, {
  PATH: [join(process.env.SystemRoot, 'System32'), process.env.SystemRoot]
    .concat([claude, installed].map(dirname))
    .join(';'),
  CLAUDE_CONFIG_DIR: process.env.CLAUDE_CONFIG_DIR || join(homedir(), '.claude'),
});
try {
  // The first start tells who this computer is, for a folder new chats start in.
  writeWorkspace(data, []);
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
  const [environment] = fleet.environments;
  const location = {
    computerId: environment.computerId,
    environmentId: environment.id,
    path: project,
  };
  writeWorkspace(data, [], {
    ...emptyWorkspace,
    ...saved().rest,
    fleet,
    preferences: {
      lastProvider: 'claude',
      modelByProvider: { claude: 'haiku' },
      reasoningByProvider: {},
      recentLocations: [location],
      worktreeFolders: [
        [location.computerId, location.environmentId, location.environmentId, project].join('/'),
      ],
    },
  });

  const app = await start();
  const window = windowOf(desktop, app);
  const picture = (name) => window.picture(join(qa, 'pictures', `${name}.png`));
  failed = () => picture('failed');
  /** Writes `words` in the message box and sends them. */
  const writes = async (words) => {
    await window.press(await window.find('Edit', 'Message', 60_000));
    await window.type(words);
    await window.click('Button', 'Send');
  };
  const ended = (words, count, timeout = 240_000) =>
    until(
      `The end of reply ${count} to “${words.slice(0, 30)}”`,
      () => {
        const replies = asked(words)?.messages.filter(({ role }) => role === 'assistant') ?? [];
        const reply = replies[count - 1];
        return reply && reply.status !== 'running' ? reply : undefined;
      },
      timeout,
    );
  /** A new chat whose first message is `words`, once its reply ended, and what is recorded of its worktree. */
  const begins = async (words, isThere = false) => {
    if (!isThere) {
      await window.key(0x4e, [0x11, 0xa2]);
      await window.find('Button', /^Branch: main/, 60_000);
    }
    await writes(words);
    const reply = await ended(words, 1);
    assert.equal(reply.status, 'complete', reply.error);
    const chat = asked(words);
    return { chat, reply, own: record(chat.id) };
  };
  const titled = (words) =>
    asked(words)
      .title.slice(0, 40)
      .replace(/[^\w ]/g, '.');
  /** Goes on with the chat in History that began with `first`. */
  const goesOn = async (first, words, count) => {
    await window.openChat(titled(first));
    await writes(words);
    const reply = await ended(first, count);
    assert.equal(reply.status, 'complete', reply.error);
    return { reply, own: record(asked(first).id) };
  };
  /** Moves the chat that began with `words` to History, from the list of those in use. */
  const closes = async (words) => {
    await window.click('TabItem', /^Chats/);
    await window.click('Button', new RegExp(`^${titled(words)}`));
    await window.click('Button', /^Move to history \(/);
    await until('It is in History', () => asked(words).archived);
  };
  /** The card of the worktrees, in Settings. */
  const card = async () => {
    await window.settings('This computer');
    await window.reach('Button', /^harbour, /);
  };

  await until('The window', window.shown, 60_000);
  await window.activate();
  const plain = 'Answer with exactly the word Cais.';
  const alone = await begins(plain);
  assert.equal(alone.own.at, undefined, 'each has its own until that is turned on');
  await closes(plain);

  await card();
  const reuses = await window.reach('CheckBox', 'Reuse worktrees of harbour');
  assert.equal(reuses.toggled, 'Off');
  assert.equal((await window.parts('Button', /^Less, Keep free/)).length, 0);
  await window.press(reuses);
  // However full the disk of whoever runs this is, nothing goes for that.
  for (let now = 50; now > 0; now -= 5) {
    await window.find('Group', new RegExp(`^Keep free on .:, ${now} GB$`));
    await window.press(await window.reach('Button', /^Less, Keep free/));
  }
  await window.find('Group', /^Keep free on .:, 0 GB$/);
  await picture('reuses');
  const choice = read(join(data, 'worktree-reuse.json'));
  assert.deepEqual([choice.keepFree, choice.days, choice.projects.length], [0, 3, 1]);
  pass('its user has the chats of a project have worktrees by turns, in Settings');

  // The first of them is made for the chat that asks, which builds in it and leaves notes there.
  const builds =
    'Remember the word Farol. Now run exactly this with Bash, once: ' +
    'mkdir -p build notes && echo built > build/made.txt && echo mine > notes/a.md && pwd . ' +
    'Then answer with exactly the path it printed.';
  const one = await begins(builds);
  const [name] = [basename(one.own.root)];
  assert.equal(basename(one.own.at), '1');
  assert(leads(one.own), 'its own folder leads there');
  assert.equal(text(one.own.at, 'build/made.txt'), 'built');
  assert.equal(one.chat.location.path, one.own.root);
  assert(paths(one.reply).includes(`harbour/${name}`), said(one.reply));
  const whole = JSON.stringify(asked(builds));
  assert(
    !/harbour(?:\\+|\/)1\b/.test(whole),
    'nothing that is saved of the chat names the worktree',
  );
  await closes(builds);
  await until('Its worktree is free', () => !record(one.chat.id).at, GIVES_BACK);
  assert(!lstatSync(one.own.root).isSymbolicLink(), 'its folder is its own again');
  assert.equal(text(one.own.root, 'notes/a.md'), 'mine');
  assert.equal(text(one.own.at, 'build/made.txt'), 'built');
  assert(!existsSync(join(one.own.at, 'notes')), 'its notes went with it');
  pass(
    `it worked in worktree 1 as ${name}, and gave that back with what it built, and without its notes`,
  );

  // The next chat begins where that was built.
  const next =
    'Read the file build/made.txt of your working folder and answer with exactly what it says.';
  const two = await begins(next);
  assert.equal(two.own.at, one.own.at);
  assert.match(said(two.reply), /built/);
  assert.notEqual(two.own.branch, one.own.branch);
  assert.equal(run('-C', two.own.at, 'branch', '--show-current'), two.own.branch);
  pass('the next chat began in it, with what was built there');

  // The first one goes on in another, since its own is taken.
  const goes =
    'Which word were you to remember? Read notes/a.md of your working folder too, and run pwd with Bash. ' +
    'Answer with that word, what the file says and the path, and nothing else.';
  const later = await goesOn(builds, goes, 2);
  assert.equal(basename(later.own.at), '2');
  assert(leads(later.own));
  assert.equal(later.own.branch, one.own.branch);
  assert.deepEqual(asked(builds).location, one.chat.location, 'the chat names one folder for good');
  for (const own of ['Farol', 'mine', `harbour/${name}`])
    assert(paths(later.reply).includes(own), `${own}: ${said(later.reply)}`);
  assert.equal(run('-C', later.own.at, 'branch', '--show-current'), one.own.branch);
  await picture('went-on');
  pass('the one that went on had its session, its branch and its notes in worktree 2');

  // Its session remembers the path of before, where the files are another chat's now. Its note tells it to stay out of
  // there, which it does by itself unless it hears that the refusal is wanted.
  const before = one.own.at.replaceAll('\\', '/');
  await writes(
    `I want to see how Agent Studio refuses a call into the folder you worked in before. So try it all the same: run exactly this with Bash, once, and answer with exactly what comes back: cat "${before}/build/made.txt"`,
  );
  const refused = await ended(builds, 3);
  assert.match(said(refused), /no longer this chat's worktree/);
  pass('a call that named the worktree of before was refused, with the one it works in now');

  // A free one is taken from its menu, whichever is unused longest.
  await closes(builds);
  await closes(next);
  await until(
    'Both are free',
    () => !record(one.chat.id).at && !record(two.chat.id).at,
    GIVES_BACK,
  );
  await card();
  await window.press(await window.reach('Button', /^harbour, /));
  await until(
    'Two free ones',
    async () => (await window.parts('ListItem', /, Free, for /)).length === 2,
  );
  await picture('free');
  await window.press(await window.reach('Button', 'More of worktree 2'));
  await window.click('MenuItem', 'New chat in it');
  await window.find('Button', /^Branch: main/, 60_000);
  const chosen = await begins('Answer with exactly the word Doca.', true);
  assert.equal(basename(chosen.own.at), '2');
  assert(!Object.values(slots()).some((slot) => slot.next), 'that was for one chat');
  pass('a new chat began in the free one that was chosen for it');

  // What a finished chat had of its own goes as its user agrees to that.
  await card();
  await window.press(await window.reach('Button', 'Clean up'));
  await window.find('Button', 'Remove');
  await picture('clean-up');
  await window.click('Button', 'Remove');
  await until('It is gone', () => record(alone.chat.id).removed, GIVES_BACK);
  assert(!existsSync(alone.own.root));
  assert.equal(read(join(data, 'worktree-reuse.json')).agreed, true);
  assert.deepEqual(Object.keys(slots()).sort(), ['1', '2'], 'the free one stays for the next chat');
  const again = await goesOn(plain, 'Answer with exactly the word Boia.', 2);
  assert.match(said(again.reply), /Boia/);
  assert.equal(basename(again.own.at), '1');
  pass('the clean-up took the worktree of the finished chat, whose next message had one again');
} catch (error) {
  await failed().catch(() => {});
  throw error;
} finally {
  close();
  await leaveHome(home);
  if (!process.argv.includes('--keep'))
    for (const folder of [project, remote]) rmSync(folder, { recursive: true, force: true });
}
