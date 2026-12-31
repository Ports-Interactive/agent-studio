// Opt-in check of chats that start in a git worktree of their own
// (docs/decisions/a-chat-before-its-worktree.md) in the 2.0 window with a real agent and a real repository,
// whose checkout is made to take seconds: the chat shows as it is sent, as quickly as one that has none
// (asked for on 2026-12-28: "When creating a worktree or a chat, can it be immediate, so it feels more
// responsive?"), its worktree is made as its reply begins, and that works there. One is stopped while its
// worktree is made and goes on in it with the next message, a second chat joins one on its branch while git
// is still at it, the app ends in the middle of another, one cannot be made until its reply is tried again,
// and one is deleted while it is made and leaves nothing. In a QA build on a Windows desktop nobody sees
// (native-app.mjs).
//
//   node scripts/native-worktree-smoke.mjs [--built] [--keep]
//
// It runs a few short real Claude replies (Haiku) with the CLI's own login, which CLAUDE_CONFIG_DIR names
// where it is set, as native-reply-smoke.mjs does. All else is the check's own.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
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
  sleep,
  stage,
  until,
  windowOf,
  writeWorkspace,
} from './native-app.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
// Git for Windows takes no worktree whose path is longer than 215 letters.
const qa = resolve(import.meta.dirname, '../artifacts/tree-qa');
const where = (program) =>
  execFileSync('where.exe', [program], { encoding: 'utf8', windowsHide: true }).split(/\r?\n/);
const claude = where('claude').find((line) => line.toLowerCase().endsWith('claude.exe'));
assert(claude, 'The Claude CLI is installed.');
// As programs of Windows find it. Git Bash puts another before it, which knows no shell for a filter.
const installed = where('git').find((line) => /\\cmd\\git\.exe$/i.test(line));
assert(installed, 'Git for Windows is installed.');

if (!process.argv.includes('--built')) build();
const { home, data } = freshHome(qa);

/** How long git takes over a checkout of the repository, by a filter one of its files goes through. */
const SECONDS = 6;
const project = join(qa, 'harbour');
rmSync(project, { recursive: true, force: true });
mkdirSync(join(project, 'src'), { recursive: true });
const git = (...args) =>
  execFileSync('git', ['-C', project, ...args], { encoding: 'utf8', windowsHide: true }).trim();
execFileSync('git', ['init', '--quiet', '--initial-branch', 'main', project], {
  windowsHide: true,
});
git('config', 'user.name', 'QA');
git('config', 'user.email', 'qa@localhost');
writeFileSync(join(project, 'src/boats.txt'), 'three boats\n');
writeFileSync(join(project, 'tide.slow'), 'low\n');
git('add', '--all');
git('commit', '--quiet', '--message', 'first');
writeFileSync(join(project, '.git/info/attributes'), '*.slow filter=slow\n');
const checksOut = (how) => git('config', 'filter.slow.smudge', how);
checksOut(`sleep ${SECONDS}; cat`);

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
/** This computer's record of a worktree, whose folder is whole once it is not `removed`. */
function record(id) {
  try {
    return JSON.parse(readFileSync(join(data, 'chat-worktrees', `${id}.json`), 'utf8'));
  } catch {
    return undefined;
  }
}
const said = (message) =>
  message.blocks
    .filter((block) => block.type === 'markdown')
    .map((block) => block.text)
    .join('\n');
const asked = (text) =>
  saved().chats.find((chat) => said(chat.messages[0] ?? { blocks: [] }) === text);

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

  let app = await start();
  let window = windowOf(desktop, app);
  const picture = (name) => window.picture(join(qa, 'pictures', `${name}.png`));
  failed = () => picture('failed');
  const shows = async (text) => (await window.parts(/./, text)).some(({ width }) => width);
  const label = (text) => new RegExp(text.slice(0, 40).replace(/[^\w ]/g, '.'));
  /** Chooses the branch the new chat starts from, which the next ones go on from. */
  const chooses = async (branch) => {
    await window.click('Button', /^Branch: /);
    await window.find('Edit', 'Find a branch');
    await window.type(branch);
    await window.key(0x0d);
    await window.find('Button', `Branch: ${branch}`);
  };
  /**
   * Writes `text` in a new chat and sends it, in a worktree of its own unless it is `plain`, and then on the
   * branch `on` where that is given. Answers when the button of the mouse was let go of over Send, and how long
   * after that the window had its chat and this check saw it there: a look at the window takes this check a
   * tenth of a second or more.
   */
  const sends = async (text, plain = false, on = undefined) => {
    await window.key(0x4e, [0x11, 0xa2]);
    await window.find('Button', /^Branch: main/, 60_000);
    if (plain) await window.click(/./, 'Worktree');
    if (on) await chooses(on);
    await window.press(await window.find('Edit', 'Message'));
    await window.type(text);
    const send = await window.find('Button', 'Send', 60_000);
    await desktop.click(Math.round(send.x + send.width / 2), Math.round(send.y + send.height / 2));
    const at = Date.now();
    // What stands in the message box is an edit field's value: the chat has it as a text of its own.
    await until('The chat', async () => {
      const [stop] = await window.parts('Button', 'Stop');
      return stop?.width && (await shows(label(text)));
    });
    const seen = Date.now() - at;
    const chat = await until('The chat as the app has it', () => asked(text));
    return { at, seen, began: Date.parse(chat.createdAt) - at, chat };
  };
  /** Ends the reply that runs, by its button. Answers how long that took. */
  const stops = async (text, count) => {
    const pressed = Date.now();
    await window.click('Button', 'Stop');
    const stopped = await ended(text, count, 15_000);
    assert.equal(stopped.status, 'cancelled');
    return Date.now() - pressed;
  };
  const answers = async (text) => {
    await window.press(await window.find('Edit', 'Message'));
    await window.type(text);
    await window.click('Button', 'Send');
  };
  const ended = (text, count, timeout = 180_000) =>
    until(
      `The end of reply ${count} to “${text.slice(0, 30)}”`,
      () => {
        const replies = asked(text)?.messages.filter(({ role }) => role === 'assistant') ?? [];
        const reply = replies[count - 1];
        return reply && reply.status !== 'running' ? reply : undefined;
      },
      timeout,
    );

  await until('The window', window.shown, 60_000);
  await window.activate();
  // What a chat takes that has no worktree, to go by.
  const plain = 'Answer with exactly the word Cais.';
  const without = await sends(plain, true);
  await ended(plain, 1);
  assert.equal(without.chat.location.path, project);
  assert(!without.chat.worktree, 'it asked for none');
  await window.key(0x4e, [0x11, 0xa2]);
  await window.click(/./, 'Worktree');

  // A worktree has a file there that names it, where a repository has its folder.
  const ask = 'Read the file .git of your working folder, then answer with exactly what it says.';
  const { at, seen, began, chat } = await sends(ask);
  const names = await window.find('Button', /agent-studio\/read-the-file-git-of-your-/);
  await picture('at-once');
  assert.equal(chat.messages.at(-1).status, 'running');
  const making = await until('The record of its worktree', () => record(chat.id));
  assert(making.removed, 'its worktree is still being made');
  assert.equal(chat.worktree.branch, making.branch);
  assert.equal(chat.location.path, making.root);
  assert(names.name.includes(making.branch), names.name);
  assert(!existsSync(join(making.root, 'tide.slow')), 'its checkout goes on');
  await until('The end of the making', () => !record(chat.id).removed, 60_000);
  const made = Date.now() - at;
  assert(began < 1_000, `the window had the chat after ${began} ms`);
  const late = seen - without.seen;
  assert(late < 1_000, `its chat showed ${late} ms later than one with no worktree`);
  pass(
    `the window had the chat ${began} ms after the press and it was seen by ${seen} ms, one with no ` +
      `worktree after ${without.began} and by ${without.seen}; the worktree, which it waited for until now, ` +
      `was there after ${made} ms`,
  );
  const reply = await ended(ask, 1);
  assert.equal(reply.status, 'complete', reply.error);
  assert(said(reply).includes(making.branch.replace('agent-studio/', 'worktrees/')), said(reply));
  assert.deepEqual(asked(ask).location, chat.location, 'it works where it began');
  assert.equal(git('branch', '--show-current'), 'main');
  await picture('answered');
  pass(`its reply worked there, on ${making.branch}, and the folder stays on main`);

  // Stop ends the reply at once, and leaves the worktree to the chat's next message.
  const second = 'Answer with exactly the word Farol.';
  const { id } = (await sends(second)).chat;
  await until('Its record', () => record(id));
  const stoppedIn = await stops(second, 1);
  assert(record(id).removed, 'its worktree is still being made');
  await picture('stopped');
  await answers('Go on, please.');
  const next = await ended(second, 2);
  assert.equal(next.status, 'complete', next.error);
  assert(!record(id).removed);
  pass(
    `a chat stopped ${stoppedIn} ms after the press went on in the worktree that was made meanwhile`,
  );

  // A second chat on the branch of the first starts at once too, though git is still at that worktree.
  checksOut(`sleep ${3 * SECONDS}; cat`);
  const host = 'Answer with exactly the word Doca.';
  const own = (await sends(host)).chat;
  const { branch: shared } = await until('Its record', () => record(own.id));
  await until('Its branch', () => git('branch', '--list', shared));
  const guest = 'Answer with exactly the word Cabo.';
  const joins = await sends(guest, true, shared);
  assert(record(own.id).removed, 'its worktree is still being made');
  assert.deepEqual(joins.chat.location, own.location);
  assert.equal(joins.chat.worktree.id, own.id);
  for (const text of [host, guest]) {
    const { status, error } = await ended(text, 1);
    assert.equal(status, 'complete', error);
  }
  assert(!record(own.id).removed);
  assert.equal(git('branch', '--show-current'), 'main');
  pass(
    `a second chat on its branch was there ${joins.began} ms after the press, seen by ${joins.seen}, with ` +
      'git still at the worktree, and both replies worked in that',
  );
  checksOut(`sleep ${SECONDS}; cat`);
  await window.key(0x4e, [0x11, 0xa2]);
  await window.click(/./, 'Worktree');
  await chooses('main');

  // The app ends while git checks one out, and goes on with it after its next start.
  const cut = 'Answer with exactly the word Boia.';
  const interrupted = (await sends(cut)).chat;
  const { root: half } = await until('Its record', () => record(interrupted.id));
  await until('The beginning of its checkout', () => existsSync(join(half, '.git')));
  process.kill(app);
  await until('The end of the app', () => !running(app));
  app = await start();
  window = windowOf(desktop, app);
  await until('The window after its start', window.shown);
  await window.activate();
  await window.openChat(label(asked(cut).title).source);
  await answers('Go on, please.');
  const later = await ended(cut, 2);
  assert.equal(later.status, 'complete', later.error);
  assert(!record(interrupted.id).removed);
  assert.equal(readFileSync(join(half, 'tide.slow'), 'utf8').trim(), 'low');
  assert.equal(
    execFileSync('git', ['-C', half, 'status', '--porcelain'], {
      encoding: 'utf8',
      windowsHide: true,
    }),
    '',
  );
  pass('one the app ended in the middle of is whole for the chat after the next start');

  // What git cannot check out says why in the reply, which makes it once it is tried again.
  git('config', 'filter.slow.required', 'true');
  checksOut('false');
  const fails = 'Answer with exactly the word Molhe.';
  await sends(fails);
  const error = await ended(fails, 1, 60_000);
  assert.equal(error.status, 'error');
  assert.match(error.error, /^This chat's worktree could not be made\. Git: /);
  await picture('could-not');
  checksOut('cat');
  // Left so, git could not say of the next worktree whether it holds changes, and that would stay.
  git('config', '--unset', 'filter.slow.required');
  await window.click('Button', /^(Retry|Try again)$/);
  const again = await until(
    'The reply that was tried again',
    () => {
      const last = asked(fails)?.messages.at(-1);
      return last?.role === 'assistant' && last.status === 'complete' ? last : undefined;
    },
    180_000,
  );
  assert.match(said(again), /Molhe/);
  assert(existsSync(join(asked(fails).location.path, 'tide.slow')));
  pass(`a worktree git could not make said so (“${error.error.slice(0, 70)}…”), and Retry made it`);

  // The one on screen goes with its worktree, and with what the question tells of that.
  const whole = asked(fails);
  const { root: folder } = record(whole.id);
  writeFileSync(join(whole.location.path, 'draft.txt'), 'a draft\n');
  await window.click('Button', 'More');
  await window.click('MenuItem', /^Delete/);
  await window.find(/./, /with 1 uncommitted file/);
  await picture('deletes');
  await window.click('Button', 'Delete');
  const pressed = Date.now();
  await until('The chat is gone', () => !asked(fails));
  await until('Its worktree is gone', () => !record(whole.id) && !existsSync(folder), 30_000);
  const took = Date.now() - pressed;
  pass(`a chat on screen went with its worktree and the one file the question told of, in ${took} ms`);

  // One deleted while it is made leaves neither its folder nor its branch.
  checksOut(`sleep ${SECONDS}; cat`);
  const gone = 'Never mind this one.';
  const deleted = (await sends(gone)).chat;
  const { root, branch } = await until('Its record', () => record(deleted.id));
  const others = saved().chats.length - 1;
  await window.click('Button', 'More');
  await window.click('MenuItem', /^Delete/);
  await window.click('Button', 'Delete');
  await until('The chat is gone', () => !asked(gone) && saved().chats.length === others);
  await until('Its worktree is gone', () => !record(deleted.id) && !existsSync(root), 60_000);
  assert(!git('branch', '--list', branch), 'its branch went with it');
  const left = readdirSync(dirname(root));
  assert.equal(left.length, 4, `${left}`);
  pass('a chat deleted while its worktree was made left nothing behind');
} catch (error) {
  await failed().catch(() => {});
  throw error;
} finally {
  close();
  await leaveHome(home);
  if (!process.argv.includes('--keep')) rmSync(project, { recursive: true, force: true });
}
