// Opt-in real-provider proof of chats that start on a branch or in a git worktree
// (docs/WORKTREES.md). Run against the isolated QA build of scripts/native-chat-worktrees.tauri.json
// (docs/VERIFICATION.md, 2026-12-06); only that identity's data and disposable repositories change.
// With the Codex login: a chat starts in a worktree made from another branch, a second one puts
// the folder on that branch with its changes stashed, the first one's worktree is removed and made
// again for its next reply, and it goes for good when its chat is deleted. A managed WSL
// distribution answers the same requests about a repository of its own.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { mkdtemp, mkdir, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { nativePage } from './native-page.mjs';

const output = 'artifacts/chat-worktrees';
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
// A checkout may turn line endings into CRLF (core.autocrlf).
const read = (path) => readFileSync(path, 'utf8').replace(/\r\n/g, '\n');
const git = (cwd, ...args) =>
  execFileSync('git', ['-C', cwd, ...args], { encoding: 'utf8' }).trim();
const page = await nativePage(19941, 'http://tauri.localhost/');
const report = { checkedAt: new Date().toISOString() };
const workspace = () => page.invoke('load_workspace');
const chatOf = async (id) => (await workspace()).conversations.find((c) => c.id === id);
const picture = async (name) => {
  await sleep(700);
  const capture = await page.cdp('Page.captureScreenshot', { format: 'png' });
  await mkdir(output, { recursive: true });
  await writeFile(`${output}/${name}.png`, Buffer.from(capture.data, 'base64'));
};
async function until(what, check, ms = 60000) {
  for (const deadline = Date.now() + ms; ; await sleep(500)) {
    const found = await check();
    if (found) return found;
    assert(Date.now() < deadline, `Timed out: ${what}`);
  }
}
/** Opens one of the toolbar's lists and chooses the option whose text holds `text`. */
const pick = (label, text) =>
  page.evaluate(
    async (label, text) => {
      const wait = () => new Promise((resolve) => setTimeout(resolve, 300));
      document.querySelector(`[role="combobox"][aria-label="${label}"]`).click();
      await wait();
      const find = () =>
        [...document.querySelectorAll('[role="option"]')].find((o) => o.textContent.includes(text));
      const field = document.querySelector('[role="searchbox"]');
      if (field) {
        field.value = text;
        field.dispatchEvent(new Event('input', { bubbles: true }));
        await wait();
      }
      const option = find();
      if (!option) throw new Error(`No ${label} option ${text}`);
      option.click();
      await wait();
    },
    label,
    text,
  );
const shown = (label) =>
  page.evaluate(
    (label) =>
      document.querySelector(`[role="combobox"][aria-label="${label}"]`)?.innerText.trim() ?? null,
    label,
  );
const pressed = () =>
  page.evaluate(
    () => document.querySelector('[aria-label="Worktree"]')?.getAttribute('aria-pressed') ?? null,
  );
async function send(text) {
  await page.evaluate((text) => {
    const input = document.querySelector('[aria-label="Message"]');
    input.value = text;
    input.dispatchEvent(new Event('input', { bubbles: true }));
  }, text);
  await page.waitFor(
    () => document.querySelector('[aria-label="Send message"]')?.disabled === false,
  );
  await page.click('[aria-label="Send message"]');
}
/** The chat whose last reply, its `count`th, ended. */
const replied = (find, count) =>
  until(
    'a reply',
    async () => {
      const chat = (await workspace()).conversations.find(find);
      const replies = chat?.messages.filter((m) => m.role === 'assistant') ?? [];
      const last = chat?.messages.at(-1);
      return replies.length === count && last === replies.at(-1) && last.status !== 'running'
        ? chat
        : undefined;
    },
    300000,
  );
const textOf = (message) =>
  message.blocks
    .filter((b) => b.type === 'markdown')
    .map((b) => b.text)
    .join('\n');
/** Chooses from a chat's menu in the sidebar. */
const choose = (id, item) =>
  page.evaluate(
    async (id, item) => {
      const row = document.querySelector(`[data-conversation="${id}"]`);
      const { left, top } = row.getBoundingClientRect();
      row.dispatchEvent(
        new MouseEvent('contextmenu', {
          bubbles: true,
          cancelable: true,
          clientX: left + 20,
          clientY: top + 10,
        }),
      );
      await new Promise((resolve) => setTimeout(resolve, 300));
      const choice = [...document.querySelectorAll('[role="menuitem"]')].find(
        (e) => e.innerText.trim() === item,
      );
      if (!choice || choice.disabled) throw new Error(`Not in the menu: ${item}`);
      choice.click();
    },
    id,
    item,
  );
const dialogText = () =>
  page.evaluate(() => document.querySelector('dialog[open]')?.innerText ?? '');

let failure;
try {
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  assert.equal(
    await page.invoke('plugin:app|identifier'),
    'com.vinicius.agentstudio.chat-worktrees-qa',
  );
  await page.quitOnClose();
  await page.waitFor(() => document.querySelector('[aria-label="Message"]'));
  await sleep(3000);
  assert.equal(
    await page.evaluate(() => document.querySelector('.error-banner')?.innerText ?? null),
    null,
  );
  const installation = await page.invoke('get_installation');
  await until(
    'the Codex login',
    async () => {
      const { fleet } = await workspace();
      return fleet.connections.find(
        (c) =>
          c.environmentId === installation.id &&
          c.profile === 'existing' &&
          fleet.accounts.some((a) => a.id === c.accountId && a.provider === 'codex'),
      );
    },
    90000,
  );

  // A repository on main, with a branch that changes notes.txt and adds feature.txt, an untracked
  // file, and an ignored .env that .worktreeinclude names.
  const folder = await mkdtemp(join(tmpdir(), 'studio-worktrees-'));
  const name = folder.split(/[\\/]/).at(-1);
  git(folder, 'init', '-q', '-b', 'main');
  git(folder, 'config', 'user.email', 'qa@localhost');
  git(folder, 'config', 'user.name', 'QA');
  await writeFile(join(folder, 'notes.txt'), 'one\n');
  await writeFile(join(folder, '.gitignore'), '.env\n');
  await writeFile(join(folder, '.worktreeinclude'), '.env\n');
  git(folder, 'add', '-A');
  git(folder, 'commit', '-qm', 'first');
  git(folder, 'switch', '-qc', 'feature');
  await writeFile(join(folder, 'notes.txt'), 'one\nfeature\n');
  await writeFile(join(folder, 'feature.txt'), 'feature\n');
  git(folder, 'add', '-A');
  git(folder, 'commit', '-qm', 'feature');
  git(folder, 'switch', '-q', 'main');
  await writeFile(join(folder, 'draft.txt'), 'untracked\n');
  await writeFile(join(folder, '.env'), 'TOKEN=local\n');

  // A new chat there, with the Codex login.
  await page.button('New conversation');
  await pick('Folder', 'Browse folders');
  // The browser lists its first folder before its controls take input.
  await page.waitFor(() => document.querySelector('[aria-label="Edit path"]')?.disabled === false);
  await page.click('[aria-label="Edit path"]');
  await page.waitFor(() => document.querySelector('[aria-label="Folder path"]'));
  await page.evaluate((path) => {
    const input = document.querySelector('[aria-label="Folder path"]');
    input.value = path;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.closest('form').requestSubmit();
  }, folder);
  await page.waitFor(() =>
    [...document.querySelectorAll('button')].some(
      (b) => b.innerText.trim() === 'Use this folder' && !b.disabled,
    ),
  );
  await sleep(1000);
  await page.button('Use this folder');
  await until('the folder', async () => (await shown('Folder'))?.includes(name));
  await sleep(1000);
  await until(
    'the CLIs',
    () => page.evaluate(() => !document.body.innerText.includes('Checking this computer')),
    120000,
  );
  await pick('Agent', 'Codex');

  // Branch shows where the folder is; the chat starts in a worktree made from another branch.
  await until('the branch', async () => (await shown('Branch')) === 'main');
  assert.equal(await pressed(), 'false');
  await pick('Branch', 'feature');
  assert.equal(await shown('Branch'), 'feature');
  await page.click('[aria-label="Worktree"]');
  assert.equal(await pressed(), 'true');
  await picture('1-new-chat');
  await send(
    'Add hello please. This is an Agent Studio integration test in a disposable git repository. Do exactly this and nothing else: create a file named hello.txt in the current folder containing the single word hi. Run no other command and commit nothing. Then reply with OK, followed by the name of the git branch your instructions say this conversation works on, or NONE if they name none.',
  );
  const first = await replied((c) => c.worktree?.folder === folder, 1);
  const { worktree } = first;
  const tree = first.location.path;
  report.worktree = { ...worktree, path: tree };
  report.firstReply = textOf(first.messages.at(-1));
  assert.equal(first.messages.at(-1).status, 'complete', first.messages.at(-1).error);
  assert.equal(worktree.id, first.id);
  assert.equal(worktree.folder, folder);
  assert.equal(worktree.base, 'feature');
  assert.match(worktree.branch, /^agent-studio\/add-hello-please-this-is-an-[0-9a-f]{6}$/);
  assert.match(tree, /com\.vinicius\.agentstudio\.chat-worktrees-qa[\\/]worktrees[\\/]/);
  assert.equal(git(tree, 'branch', '--show-current'), worktree.branch);
  assert.equal(read(join(tree, 'feature.txt')), 'feature\n');
  assert.equal(read(join(tree, 'hello.txt')).trim(), 'hi');
  assert.equal(read(join(tree, '.env')), 'TOKEN=local\n');
  assert(!existsSync(join(tree, 'draft.txt')));
  // The reply read about its worktree, and the folder stayed as it was.
  assert(report.firstReply.includes(worktree.branch), report.firstReply);
  assert.equal(git(folder, 'status', '--porcelain'), '?? draft.txt');
  assert.equal(git(folder, 'branch', '--show-current'), 'main');
  // It is listed in the folder it was started in, and names its branch.
  assert((await shown('Folder')).includes(name));
  assert.equal(await shown('Branch'), worktree.branch.replace('agent-studio/', ''));
  await picture('2-chat');

  // Another chat puts the folder itself on that branch. Its changes are in the way.
  await writeFile(join(folder, 'notes.txt'), 'one\nmine\n');
  await page.click(`button[aria-label^="New conversation in ${name}"]`);
  await until('the branch', async () => (await shown('Branch')) === 'main');
  // As the last new chat there.
  assert.equal(await pressed(), 'true');
  await page.click('[aria-label="Worktree"]');
  await pick('Branch', 'feature');
  await send('This is an Agent Studio integration test. Use no tools. Reply with OK.');
  await until('the question', async () => (await dialogText()).includes('Switch to feature'));
  report.switchDialog = await dialogText();
  await picture('3-switch');
  await page.button('Stash changes');
  const second = await replied((c) => !c.worktree && c.location?.path === folder, 1);
  assert.equal(second.messages.at(-1).status, 'complete', second.messages.at(-1).error);
  assert.equal(git(folder, 'branch', '--show-current'), 'feature');
  assert.equal(read(join(folder, 'notes.txt')), 'one\nfeature\n');
  assert.match(git(folder, 'stash', 'list'), /On main: Agent Studio: before feature/);
  // A branch switched back to keeps what is not in its way.
  await page.click(`button[aria-label^="New conversation in ${name}"]`);
  await until('the branch', async () => (await shown('Branch')) === 'feature');
  await writeFile(join(folder, 'later.txt'), 'later\n');
  await pick('Branch', 'main');
  await send('This is an Agent Studio integration test. Use no tools. Reply with OK.');
  const third = await replied(
    (c) => c.id !== second.id && !c.worktree && c.location?.path === folder,
    1,
  );
  assert.equal(third.messages.at(-1).status, 'complete', third.messages.at(-1).error);
  assert.equal(git(folder, 'branch', '--show-current'), 'main');
  assert.equal(git(folder, 'status', '--porcelain'), '?? later.txt');

  // The first chat's worktree is removed while the chat stays, and made again for its next reply.
  await page.click(`[data-conversation="${first.id}"]`);
  await choose(first.id, 'Remove worktree');
  await until('what it holds', async () =>
    (await dialogText()).includes('1 uncommitted file will be lost.'),
  );
  report.removeDialog = await dialogText();
  await picture('4-remove');
  await page.button('Remove');
  await until('the removal', () => !existsSync(tree));
  await until('the dialog', async () => !(await dialogText()));
  assert.equal(git(folder, 'branch', '--list', 'agent-studio/*'), '');
  await send(
    'This is an Agent Studio integration test. Do exactly this and nothing else: create a file named again.txt in the current folder containing the single word hi. Run no other command. Then reply with OK.',
  );
  const again = await replied((c) => c.id === first.id, 2);
  assert.equal(again.messages.at(-1).status, 'complete', again.messages.at(-1).error);
  assert.equal(git(tree, 'branch', '--show-current'), worktree.branch);
  assert.equal(read(join(tree, 'again.txt')).trim(), 'hi');
  assert(!existsSync(join(tree, 'hello.txt')));
  report.secondReply = textOf(again.messages.at(-1));

  // Deleting the chat takes the worktree, once the reader knows what goes with it.
  await choose(first.id, 'Delete conversation');
  await until('what goes with it', () =>
    page.evaluate(() =>
      document.body.innerText.includes('Its worktree will be removed, with 1 uncommitted file.'),
    ),
  );
  await picture('5-delete');
  await page.button('Delete conversation');
  await until('the removal', () => !existsSync(tree));
  await until('the deletion', async () => !(await chatOf(first.id)));
  await until('its branch', () => git(folder, 'branch', '--list', 'agent-studio/*') === '');
  // Only the folder's own checkout is left.
  assert.match(git(folder, 'worktree', 'list'), /^.+ \[main\]$/);

  // A distribution this computer manages answers about its own repositories.
  const { fleet } = await workspace();
  const wsl = fleet.environments.find((e) => e.platform === 'wsl' && e.distribution);
  if (wsl) {
    const bash = (script) =>
      execFileSync('wsl.exe', ['-d', wsl.distribution, '--exec', 'bash', '-c', script], {
        encoding: 'utf8',
      }).trim();
    const place = bash(
      'set -e; d=$(mktemp -d /tmp/studio-worktrees-XXXXXX); cd "$d"; git init -q -b main; git config user.email qa@localhost; git config user.name QA; echo one > a.txt; git add -A; git commit -qm first; git branch feature; echo "$d"',
    );
    const ask = (request) =>
      page.evaluate(
        (environmentId, request) =>
          window.__TAURI_INTERNALS__
            .invoke('manage_repository', { environmentId, request })
            .catch((error) => ({ error: String(error) })),
        wsl.id,
        request,
      );
    const listed = await ask({ op: 'branches', path: place });
    assert.deepEqual([listed.current, listed.branches?.length], ['main', 2], JSON.stringify(listed));
    const id = crypto.randomUUID();
    const made = await ask({ op: 'create', id, path: place, branch: 'feature', name: 'wsl-check' });
    assert.match(
      made.path ?? JSON.stringify(made),
      /\/\.local\/share\/com\.vinicius\.agentstudio\.chat-worktrees-qa\/worktrees\//,
    );
    assert.equal(bash(`git -C '${made.path}' branch --show-current`), made.branch);
    const held = await ask({ op: 'inspect', id });
    assert.deepEqual(held, { files: 0, commits: 0, kept: false });
    assert.equal(await ask({ op: 'remove', id, discard: false, forget: true }), null);
    assert.equal(bash(`test -e '${made.path}' && echo there || echo gone`), 'gone');
    const switched = await ask({ op: 'switch', path: place, branch: 'feature' });
    assert.deepEqual(switched, { result: 'done' });
    assert.equal(bash(`git -C '${place}' branch --show-current`), 'feature');
    bash(`rm -rf -- '${place}'`);
    report.wsl = { distribution: wsl.distribution, made };
  }
  assert.deepEqual(page.errors, []);
  console.log(JSON.stringify(report, null, 2));
} catch (error) {
  failure = error;
  await picture('failure').catch(() => {});
} finally {
  report.errors = page.errors;
  await mkdir(output, { recursive: true });
  await writeFile(`${output}/native-report.json`, JSON.stringify(report, null, 2));
  // Closing from the title bar releases the app's parked CLIs.
  await page.button('Close window').catch(() => {});
  page.close();
}
if (failure) console.error(failure);
// The debugging socket can outlive its close request and keep Node running.
process.exit(failure ? 1 : 0);
