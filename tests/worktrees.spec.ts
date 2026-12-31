import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

// Where a new chat in a git repository starts: on a branch of its folder, or in
// a worktree of its own.

const studio = 'C:\\Projects\\studio';
const worktrees = 'C:\\Users\\test\\AppData\\Local\\studio\\worktrees\\studio';
const repository = {
  repository: true,
  current: 'main',
  default: 'main',
  branches: [
    { name: 'feature/search', remote: 'origin' },
    { name: 'develop' },
    { name: 'fix-login', worktree: 'C:\\Projects\\studio-login' },
    { name: 'main' },
  ],
};

const composer = (page: Page) => page.getByRole('textbox', { name: 'Message', exact: true });
const send = (page: Page) => page.getByRole('button', { name: 'Send message', exact: true });
const branch = (page: Page) => page.getByRole('combobox', { name: 'Branch', exact: true });
const folder = (page: Page) => page.getByRole('combobox', { name: 'Folder', exact: true });
// Worktree sits in the branch's popover, below the branches.
const worktree = (page: Page) => page.getByRole('checkbox', { name: 'Worktree', exact: true });
const toolbar = (page: Page) => page.locator('.chat-configuration');
const composerRow = (page: Page) => page.locator('.composer-bottom');
const rows = (page: Page) => page.locator('#conversation-panel-active .conversation-item');
const drafts = (page: Page) => page.locator('#conversation-panel-active .scratch-item');
const folders = (page: Page) =>
  page.locator('#conversation-panel-active .folder-group-toggle').allInnerTexts();

type Call = { op: string; [key: string]: unknown };
const calls = async (page: Page, op: string) =>
  ((await page.evaluate(() => (window as any).repositoryCalls ?? [])) as Call[]).filter(
    (call) => call.op === op,
  );
const requests = (page: Page) =>
  page.evaluate(() => (window as any).runRequests ?? []) as Promise<
    {
      runId: string;
      conversationId: string;
      location?: { path: string };
      worktree?: unknown;
      mentions?: unknown;
    }[]
  >;
const saved = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-workspace')!));
const keep = (page: Page, key: string, value: unknown) =>
  page.evaluate(([key, value]) => localStorage.setItem(key, value), [key, JSON.stringify(value)]);
const hold = (page: Page, op: string) =>
  page.evaluate((op) => ((window as any).holdRepository = [op]), op);
const release = (page: Page) => page.evaluate(() => (window as any).releaseRepository());
// Ends a reply the mock CLI holds open.
const finish = (page: Page, runId: string, text = 'Done') =>
  page.evaluate(
    ({ runId, text }) => {
      const run = (window as any).capabilityRuns[runId];
      run.emit({ kind: 'text', text });
      run.finish('complete');
    },
    { runId, text },
  );
// Once what fades in is there.
async function picture(page: Page, name: string) {
  await page.evaluate(() =>
    Promise.all(
      document
        .getAnimations()
        .filter((a) => a.effect?.getComputedTiming().iterations !== Infinity)
        .map((a) => a.finished.catch(() => {})),
    ),
  );
  await page.screenshot({ path: `artifacts/worktree-${name}.png` });
}
async function chooseBranch(page: Page, name: string) {
  await branch(page).click();
  await page.getByRole('option', { name, exact: true }).click();
}
// Chooses Worktree in the branch's popover, then closes it.
async function chooseWorktree(page: Page, on = true) {
  if ((await branch(page).getAttribute('aria-expanded')) !== 'true') await branch(page).click();
  await worktree(page).setChecked(on);
  await page.keyboard.press('Escape');
  await expect(worktree(page)).toHaveCount(0);
}
async function open(page: Page, found: unknown = repository) {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await keep(page, 'test-repository', found);
  await chooseTestFolder(page);
}
// Has new worktrees kept in another folder from now on, and comes back to the chat.
async function keepElsewhere(page: Page) {
  const settings = page.getByRole('button', { name: 'Settings', exact: true });
  await settings.click();
  const section = page.getByRole('region', { name: 'Worktrees', exact: true });
  await section.getByRole('button', { name: 'Change', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Choose a folder' });
  await dialog.getByRole('button', { name: 'Use this folder', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await settings.click();
}
// Starts a chat in a worktree of its own and ends its first reply.
async function startApart(page: Page, text: string) {
  if (!(await branch(page).getAttribute('title'))?.startsWith('Worktree')) await chooseWorktree(page);
  await composer(page).fill(text);
  const before = (await requests(page)).length;
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(before + 1);
  const request = (await requests(page))[before];
  await finish(page, request.runId);
  await expect(page.getByTestId('message').last()).toHaveAttribute('data-status', 'complete');
  return request;
}

test('a new chat starts in a worktree of its own, made from the branch chosen', async ({ page }) => {
  await open(page);
  // One button in the composer's row says on hover where the chat starts: on the branch the
  // folder is on, in the folder itself. The toolbar above keeps its own settings.
  await expect(composerRow(page).getByRole('combobox', { name: 'Branch' })).toHaveAttribute(
    'title',
    'Branch · main',
  );
  await expect(branch(page)).not.toHaveClass(/accent/);
  await expect(toolbar(page).getByRole('combobox', { name: 'Branch' })).toHaveCount(0);
  // Its popover holds the branches and, below them, Worktree, which leaves it open.
  await branch(page).click();
  const search = page.getByRole('searchbox', { name: 'Find a branch' });
  await expect(search).toBeFocused();
  await expect(worktree(page)).not.toBeChecked();
  await worktree(page).check();
  await expect(worktree(page)).toBeChecked();
  await expect(search).toBeFocused();
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from main');
  await expect(branch(page)).toHaveClass(/accent/);
  await picture(page, 'popover');
  await page.getByRole('option', { name: 'develop', exact: true }).click();
  await expect(worktree(page)).toHaveCount(0);
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from develop');
  // Nothing happens before the message is sent.
  expect(await calls(page, 'create')).toEqual([]);
  expect(await calls(page, 'switch')).toEqual([]);
  await picture(page, 'new-chat');

  await composer(page).fill('Fix the login page, please!');
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(1);
  const [made] = await calls(page, 'create');
  expect(made).toMatchObject({ path: studio, branch: 'develop', name: 'fix-the-login-page-please' });
  // Its CLI works in the worktree, which is named after its message.
  const [request] = await requests(page);
  expect(request.location?.path.startsWith(`${worktrees}\\fix-the-login-page-please-`)).toBe(true);
  expect(made.id).toBe(request.conversationId);
  const [chat] = (await saved(page)).conversations;
  expect(chat.location.path).toBe(request.location?.path);
  expect(chat.worktree).toEqual({
    id: chat.id,
    folder: studio,
    branch: expect.stringMatching(/^agent-studio\/fix-the-login-page-please-[0-9a-f]{6}$/),
    base: 'develop',
  });

  // The chat is listed in its project's folder, and shows its worktree quietly, naming its branch
  // and folder on hover.
  await expect(rows(page)).toHaveCount(1);
  expect(await folders(page)).toEqual([expect.stringContaining('studio')]);
  await expect(folder(page)).toHaveAttribute('title', studio);
  await expect(branch(page)).toHaveCount(0);
  const mark = composerRow(page).getByRole('img', { name: `Worktree · ${chat.worktree.branch}` });
  await expect(mark).toHaveAttribute('title', `Worktree · ${chat.worktree.branch}\n${chat.location.path}`);
  await finish(page, request.runId);
  await expect(page.getByTestId('message').last()).toHaveAttribute('data-status', 'complete');
  await picture(page, 'chat');

  // A new chat in that folder starts from the branch last chosen there, in a worktree as well.
  await page.getByRole('button', { name: 'New conversation in studio' }).click();
  await expect(folder(page)).toHaveAttribute('title', studio);
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from develop');
  await composer(page).fill('And its tests');
  await send(page).click();
  await expect.poll(async () => (await calls(page, 'create')).length).toBe(2);
  expect((await calls(page, 'create'))[1]).toMatchObject({ path: studio, branch: 'develop' });
  await finish(page, (await requests(page))[1].runId);
  await page.getByRole('button', { name: 'New conversation in studio' }).click();
  // Both stay chosen over a restart, for that folder only.
  await expect
    .poll(async () => (await saved(page)).preferences.worktreeFolders?.length)
    .toBe(1);
  expect(Object.values((await saved(page)).preferences.branchByFolder)).toEqual([
    { branch: 'develop', on: 'main' },
  ]);
  await page.reload();
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from develop');
  await folder(page).click();
  await page.getByRole('option', { name: 'Standalone', exact: true }).click();
  await expect(branch(page)).toHaveCount(0);
});

test('a new chat shows as it is sent, before its worktree is there', async ({ page }) => {
  // Its computer says where a worktree goes, as every one from 2.0.5 on.
  const apart = { before: `${worktrees}\\`, after: '\\app' };
  await open(page, { ...repository, apart });
  await chooseBranch(page, 'develop');
  await chooseWorktree(page);
  // Nothing is asked of the folder from here on, or it would wait for good.
  await page.evaluate(() => ((window as any).holdRepository = ['branches', 'create', 'switch']));
  const asked = (await calls(page, 'branches')).length;
  await composer(page).fill('Fix the login page, please!');
  await send(page).click();
  await expect(page.getByTestId('message').first()).toContainText('Fix the login page, please!');
  await expect.poll(async () => (await requests(page)).length).toBe(1);
  await expect(page.getByText('Making the worktree…')).toHaveCount(0);
  expect(await calls(page, 'create')).toEqual([]);
  expect((await calls(page, 'branches')).length).toBe(asked);
  // Its reply goes with what it is to have, and has it made where the chat works.
  const [request] = await requests(page);
  const called = `fix-the-login-page-please-${request.conversationId.slice(0, 6)}`;
  const made = {
    id: request.conversationId,
    folder: studio,
    branch: `agent-studio/${called}`,
    base: 'develop',
  };
  expect(request.location?.path).toBe(`${worktrees}\\${called}\\app`);
  expect(request.worktree).toEqual(made);
  await finish(page, request.runId);
  await expect.poll(async () => (await saved(page)).conversations[0]?.worktree).toEqual(made);
  expect((await saved(page)).conversations[0].location.path).toBe(request.location?.path);
  // The list has it under the folder it was started in.
  expect(await folders(page)).toEqual(['studio']);
});

test('a new chat goes where worktrees are kept once Settings changed that', async ({ page }) => {
  const kept = (folder: string) => ({ ...repository, apart: { before: `${folder}\\`, after: '' } });
  await open(page, kept('D:\\Trees\\studio'));
  await chooseWorktree(page);
  await keep(page, 'test-repository', kept(worktrees));
  await keepElsewhere(page);
  await composer(page).fill('Fix it');
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(1);
  expect((await requests(page))[0].location?.path).toContain(`${worktrees}\\fix-it-`);
});

test('the branch last chosen holds as Settings changes where worktrees are kept', async ({
  page,
}) => {
  await open(page);
  await chooseBranch(page, 'develop');
  await expect
    .poll(async () => Object.values((await saved(page)).preferences.branchByFolder ?? {}))
    .toEqual([{ branch: 'develop', on: 'main' }]);
  await page.reload();
  await expect(branch(page)).toHaveAttribute('title', 'Branch · develop');
  // Its folder cannot be read just then: what is known of its branches is as good as before.
  await keep(page, 'test-repository-errors', { branches: 'Git did not answer.' });
  await keepElsewhere(page);
  await expect(branch(page)).toHaveAttribute('title', 'Branch · develop');
  await composer(page).fill('In the folder');
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(1);
  expect((await requests(page))[0].location?.path).toBe(studio);
  expect(await calls(page, 'switch')).toEqual([
    expect.objectContaining({ path: studio, branch: 'develop' }),
  ]);
});

test('a worktree chosen is not passed over where its folder could not be read', async ({ page }) => {
  await open(page);
  await chooseWorktree(page);
  // Nothing is known of another folder, whose computer cannot read it.
  await keep(page, 'test-repository-errors', { branches: 'Git is not installed on this computer.' });
  await page.reload();
  await expect(composer(page)).toBeVisible();
  await chooseTestFolder(page);
  await composer(page).fill('At once');
  await send(page).click();
  await expect(page.getByText('Git is not installed on this computer.')).toBeVisible();
  await expect(composer(page)).toHaveValue('At once');
  expect(await requests(page)).toEqual([]);
});

test('a chat on another branch puts its folder on it, with its changes stashed or not', async ({
  page,
}) => {
  await open(page);
  await keep(page, 'test-switched', {
    '': { result: 'changes', files: 2, additions: 14, deletions: 3 },
  });
  await chooseBranch(page, 'develop');
  // Another branch than the folder's own wears the accent.
  await expect(branch(page)).toHaveAttribute('title', 'Branch · develop');
  await expect(branch(page)).toHaveClass(/accent/);
  await composer(page).fill('Look around');
  await send(page).click();
  const dialog = page.getByRole('dialog', { name: 'Switch to develop' });
  await expect(dialog).toContainText('main has uncommitted changes in 2 files');
  await expect(dialog).toContainText('+14');
  await picture(page, 'switch');

  // Giving up keeps the message, and starts nothing.
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await expect(composer(page)).toHaveValue('Look around');
  await expect(composer(page)).toBeEditable();
  await expect(branch(page)).toHaveAttribute('title', 'Branch · develop');
  expect(await requests(page)).toEqual([]);

  // Discarding is confirmed once more.
  await send(page).click();
  await dialog.getByRole('button', { name: 'Discard changes' }).click();
  await expect(dialog).toContainText('will be lost');
  await dialog.getByRole('button', { name: 'Back', exact: true }).click();
  await dialog.getByRole('button', { name: 'Stash changes' }).click();
  await expect(dialog).toHaveCount(0);
  await expect.poll(async () => (await requests(page)).length).toBe(1);
  expect((await calls(page, 'switch')).map((call) => call.changes)).toEqual([
    undefined,
    undefined,
    'stash',
  ]);
  // The chat works in the folder itself, and is like any other.
  const [request] = await requests(page);
  expect(request.location?.path).toBe(studio);
  const [chat] = (await saved(page)).conversations;
  expect(chat.worktree).toBeUndefined();
  await expect(branch(page)).toHaveCount(0);
  await finish(page, request.runId);

  // The next chat starts on the branch the folder has now, without a switch.
  await page.getByRole('button', { name: 'New conversation in studio' }).click();
  await expect(branch(page)).toHaveAttribute('title', 'Branch · develop');
  await expect(branch(page)).not.toHaveClass(/accent/);
  await composer(page).fill('And again');
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(2);
  expect(await calls(page, 'switch')).toHaveLength(3);
});

test('without a worktree a new chat puts its folder on the branch last chosen as well', async ({
  page,
}) => {
  await open(page);
  const another = () => page.getByRole('button', { name: 'New conversation in studio' }).click();
  // Somebody else puts the folder on a branch, which coming back to the window shows.
  const put = async (current: string) => {
    await keep(page, 'test-repository', { ...repository, current });
    await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  };
  await chooseWorktree(page);
  await chooseBranch(page, 'develop');
  await startApart(page, 'Apart');
  await another();
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from develop');
  // Turning Worktree off leaves the branch as it is, and the message puts the folder on it.
  await chooseWorktree(page, false);
  await expect(branch(page)).toHaveAttribute('title', 'Branch · develop');
  await expect(branch(page)).toHaveClass(/accent/);
  await composer(page).fill('In the folder');
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(2);
  expect((await requests(page))[1].location?.path).toBe(studio);
  expect(await calls(page, 'switch')).toEqual([
    expect.objectContaining({ path: studio, branch: 'develop' }),
  ]);
  await finish(page, (await requests(page))[1].runId);

  // The folder is there from then on, and goes on from wherever somebody puts it next.
  await another();
  await expect(branch(page)).toHaveAttribute('title', 'Branch · develop');
  await expect(branch(page)).not.toHaveClass(/accent/);
  await put('main');
  await expect(branch(page)).toHaveAttribute('title', 'Branch · main');
  await composer(page).fill('Where it is now');
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(3);
  expect(await calls(page, 'switch')).toHaveLength(1);
  await finish(page, (await requests(page))[2].runId);
  // A worktree is made from the last one chosen all the same.
  await another();
  await chooseWorktree(page);
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from develop');
  await chooseWorktree(page, false);
  await expect(branch(page)).toHaveAttribute('title', 'Branch · main');

  // One chosen without a worktree is the next chat's too, also where the first was left before
  // anything was written, until somebody puts the folder elsewhere.
  await chooseBranch(page, 'develop');
  await rows(page).filter({ hasText: 'Apart' }).click();
  await another();
  await expect(branch(page)).toHaveAttribute('title', 'Branch · develop');
  await expect(branch(page)).toHaveClass(/accent/);
  await put('feature/search');
  await expect(branch(page)).toHaveAttribute('title', 'Branch · feature/search');
  await expect(branch(page)).not.toHaveClass(/accent/);
});

test('a message sent before the repository was read waits for where its chat starts', async ({
  page,
}) => {
  await open(page);
  await chooseBranch(page, 'develop');
  await expect
    .poll(async () => Object.values((await saved(page)).preferences.branchByFolder ?? {}))
    .toEqual([{ branch: 'develop', on: 'main' }]);
  await page.addInitScript(() => ((window as any).holdRepository = ['branches']));
  // The folder is on the branch it was on, and the message puts it on the one last chosen.
  await page.reload();
  await expect.poll(async () => (await calls(page, 'branches')).length).toBe(1);
  await expect(branch(page)).toHaveCount(0);
  await composer(page).fill('At once');
  await send(page).click();
  await expect(composer(page)).not.toBeEditable();
  expect(await requests(page)).toEqual([]);
  await release(page);
  await expect.poll(async () => (await requests(page)).length).toBe(1);
  expect(await calls(page, 'switch')).toHaveLength(1);

  // Somebody has put it elsewhere meanwhile, which only the reading tells: there it stays.
  await finish(page, (await requests(page))[0].runId);
  await page.getByRole('button', { name: 'New conversation in studio' }).click();
  await release(page);
  await chooseBranch(page, 'main');
  await expect
    .poll(async () => Object.values((await saved(page)).preferences.branchByFolder ?? {}))
    .toEqual([{ branch: 'main', on: 'develop' }]);
  await keep(page, 'test-repository', { ...repository, current: 'feature/search' });
  await page.reload();
  await expect.poll(async () => (await calls(page, 'branches')).length).toBe(1);
  await composer(page).fill('At once again');
  await send(page).click();
  await release(page);
  await expect.poll(async () => (await requests(page)).length).toBe(1);
  expect(await calls(page, 'switch')).toEqual([]);
});

test('chats replying in the folder are named before its branch changes under them', async ({
  page,
}) => {
  await open(page);
  await composer(page).fill('Work here');
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(1);
  await page.getByRole('button', { name: 'New conversation in studio' }).click();
  await chooseBranch(page, 'develop');
  await composer(page).fill('Work there');
  await send(page).click();
  const dialog = page.getByRole('dialog', { name: 'Switch to develop' });
  await expect(dialog).toContainText('Another chat is working in this folder.');
  expect(await calls(page, 'switch')).toEqual([]);
  // What the folder holds is learned as it is switched.
  await keep(page, 'test-switched', {
    '': { result: 'changes', files: 1, additions: 1, deletions: 0 },
  });
  await dialog.getByRole('button', { name: 'Switch', exact: true }).click();
  await expect(dialog).toContainText('uncommitted changes in 1 file');
  await keep(page, 'test-repository-errors', { switch: 'Git: cannot lock the index' });
  await dialog.getByRole('button', { name: 'Commit as WIP' }).click();
  await expect(dialog.getByRole('alert')).toContainText('Git: cannot lock the index');
  await keep(page, 'test-repository-errors', {});
  await dialog.getByRole('button', { name: 'Commit as WIP' }).click();
  await expect.poll(async () => (await requests(page)).length).toBe(2);
});

test('a branch another worktree has is worked on there', async ({ page }) => {
  await open(page);
  await keep(page, 'test-switched', {
    '': { result: 'elsewhere', path: 'C:\\Projects\\studio-login' },
  });
  await chooseBranch(page, 'fix-login');
  await composer(page).fill('Go on with it');
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(1);
  expect((await requests(page))[0].location?.path).toBe('C:\\Projects\\studio-login');
  const [chat] = (await saved(page)).conversations;
  // It is the user's own, which deleting the chat leaves alone.
  expect(chat.worktree).toEqual({ folder: studio, branch: 'fix-login' });
  expect(await folders(page)).toEqual([expect.stringContaining('studio')]);
  await expect(
    composerRow(page).getByRole('img', { name: 'Worktree · fix-login', exact: true }),
  ).toHaveAttribute('title', 'Worktree · fix-login\nC:\\Projects\\studio-login');
  // One Agent Studio makes for another chat is shared with that.
  const id = '3f2a9c1e-5b7d-4e21-9a40-c1d2e3f4a5b6';
  const path = 'C:\\Projects\\studio-login';
  await keep(page, 'test-switched', { '': { result: 'elsewhere', path, id, base: 'develop' } });
  await finish(page, (await requests(page))[0].runId);
  await page.getByRole('button', { name: 'New conversation in studio' }).click();
  await chooseBranch(page, 'fix-login');
  await composer(page).fill('Go on with it too');
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(2);
  expect((await requests(page))[1].worktree).toEqual({
    id,
    folder: studio,
    branch: 'fix-login',
    base: 'develop',
  });
});

test('a start that fails keeps the message, and one given up leaves nothing', async ({ page }) => {
  await open(page);
  await chooseWorktree(page);
  await composer(page).fill('Fix the parser');
  await keep(page, 'test-repository-errors', { create: 'Git: no space left on device' });
  await send(page).click();
  await expect(page.getByRole('alert').filter({ hasText: 'no space left' })).toBeVisible();
  await expect(composer(page)).toHaveValue('Fix the parser');
  expect(await requests(page)).toEqual([]);
  expect((await saved(page)).conversations).toEqual([]);

  // While it is made the message waits, and Cancel takes it back.
  await keep(page, 'test-repository-errors', {});
  await hold(page, 'create');
  await send(page).click();
  const status = page.getByRole('status').filter({ hasText: 'Making the worktree…' });
  await expect(status).toBeVisible();
  await expect(page.getByRole('alert').filter({ hasText: 'no space left' })).toHaveCount(0);
  await expect(composer(page)).not.toBeEditable();
  await expect(send(page)).toBeDisabled();
  for (const control of [branch(page), folder(page)]) await expect(control).toBeDisabled();
  await status.getByRole('button', { name: 'Cancel' }).click();
  await expect(status).toHaveCount(0);
  await expect(composer(page)).toBeEditable();
  await release(page);
  // What was made meanwhile goes.
  await expect.poll(async () => (await calls(page, 'remove')).length).toBe(1);
  const [, given] = await calls(page, 'create');
  expect(await calls(page, 'remove')).toEqual([
    expect.objectContaining({ id: given.id, discard: true, forget: true }),
  ]);
  expect(await requests(page)).toEqual([]);

  // Sent again it starts as usual.
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(1);
});

test('a chat left while its worktree is made begins out of sight', async ({ page }) => {
  await open(page);
  await startApart(page, 'First chat');
  await page.getByRole('button', { name: 'New conversation in studio' }).click();
  await hold(page, 'create');
  await composer(page).fill('Second chat');
  await send(page).click();
  await expect(page.getByRole('status').filter({ hasText: 'Making the worktree…' })).toBeVisible();
  await rows(page).filter({ hasText: 'First chat' }).click();
  await composer(page).fill('A draft of mine');
  await release(page);
  await expect.poll(async () => (await requests(page)).length).toBe(2);
  // The open chat and what is written in it stay.
  await expect(rows(page)).toHaveCount(2);
  await expect(rows(page).filter({ hasText: 'First chat' })).toHaveAttribute('aria-current', 'page');
  await expect(composer(page)).toHaveValue('A draft of mine');
  await expect(drafts(page)).toHaveCount(0);
  await rows(page).filter({ hasText: 'Second chat' }).click();
  await expect(page.getByTestId('message').first()).toContainText('Second chat');
  await expect(composer(page)).toHaveValue('');

  // One whose start fails out of sight stays a draft, and says why.
  await rows(page).filter({ hasText: 'First chat' }).click();
  await page.getByRole('button', { name: 'New conversation in studio' }).click();
  await hold(page, 'create');
  await keep(page, 'test-repository-errors', { create: 'Git: the disk is full' });
  await composer(page).fill('Third chat');
  await send(page).click();
  await expect(page.getByRole('status').filter({ hasText: 'Making the worktree…' })).toBeVisible();
  await rows(page).filter({ hasText: 'First chat' }).click();
  await release(page);
  await expect(page.getByText('A new chat could not start: Git: the disk is full')).toBeVisible();
  await expect(drafts(page)).toHaveCount(1);
  await drafts(page).click();
  await expect(composer(page)).toHaveValue('Third chat');
  await expect(composer(page)).toBeEditable();
});

test('a draft keeps the branch and the worktree chosen for it', async ({ page }) => {
  await open(page);
  await chooseBranch(page, 'develop');
  await composer(page).fill('On develop');
  await page.getByRole('button', { name: 'New conversation in studio' }).click();
  await expect(branch(page)).toHaveAttribute('title', 'Branch · develop');
  await chooseBranch(page, 'main');
  await chooseWorktree(page);
  await composer(page).fill('On main, apart');
  await drafts(page).filter({ hasText: 'On develop' }).click();
  // It chose no worktree, so it follows the folder's last choice.
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from develop');
  await expect
    .poll(() =>
      page.evaluate(() =>
        (JSON.parse(localStorage.getItem('test-drafts') ?? 'null')?.drafts ?? [])
          .map((draft: any) => [draft.text, draft.scratch?.branch, draft.scratch?.worktree])
          .sort(),
      ),
    )
    .toEqual([
      ['On develop', 'develop', undefined],
      ['On main, apart', 'main', true],
    ]);
  await page.reload();
  await drafts(page).filter({ hasText: 'On develop' }).click();
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from develop');
  // A branch that is gone gives way to the folder's own.
  await keep(page, 'test-repository', {
    ...repository,
    branches: repository.branches.filter(({ name }) => name !== 'develop'),
  });
  await drafts(page).filter({ hasText: 'On main, apart' }).click();
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from main');
  await drafts(page).filter({ hasText: 'On develop' }).click();
  await branch(page).click();
  await expect(worktree(page)).toBeChecked();
  await expect(page.getByRole('option', { name: 'develop', exact: true })).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from main');
});

test('a draft goes on from the branch it began with, whatever other chats choose', async ({
  page,
}) => {
  await open(page);
  const another = () => page.getByRole('button', { name: 'New conversation in studio' }).click();
  await chooseWorktree(page);
  await chooseBranch(page, 'develop');
  await startApart(page, 'First');
  await another();
  await composer(page).fill('Later, from develop');
  await another();
  await chooseBranch(page, 'feature/search');
  await composer(page).fill('From the other one');
  const later = drafts(page).filter({ hasText: 'Later, from develop' });
  await later.click();
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from develop');
  await expect
    .poll(() =>
      page.evaluate(() =>
        (JSON.parse(localStorage.getItem('test-drafts') ?? 'null')?.drafts ?? [])
          .map((draft: any) => [draft.text, draft.scratch?.branch, draft.scratch?.lastBranch])
          .sort(),
      ),
    )
    .toEqual([
      ['From the other one', 'feature/search', { branch: 'develop', on: 'main' }],
      ['Later, from develop', undefined, { branch: 'develop', on: 'main' }],
    ]);
  await page.reload();
  await later.click();
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from develop');
  await send(page).click();
  await expect.poll(async () => (await calls(page, 'create')).at(-1)?.branch).toBe('develop');
  // The next new chat has the one chosen last.
  await another();
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from feature/search');
});

test('only a new chat in a git repository has them', async ({ page }) => {
  await open(page, { repository: false, branches: [] });
  await expect.poll(async () => (await calls(page, 'branches')).length).toBeGreaterThan(0);
  await expect(branch(page)).toHaveCount(0);

  // The folder became one: returning to the window shows it.
  await keep(page, 'test-repository', { ...repository, current: undefined, commit: 'a1b2c3d' });
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect(branch(page)).toBeVisible();
  // A folder on no branch names its commit.
  await expect(branch(page)).toHaveAttribute('title', 'Commit · a1b2c3d');
  await expect(branch(page)).not.toHaveClass(/accent/);

  // A comparison makes worktrees of its own.
  await page.getByRole('button', { name: 'Compare', exact: true }).click();
  await expect(branch(page)).toHaveCount(0);
  await page.getByRole('button', { name: 'Compare', exact: true }).click();
  await expect(branch(page)).toBeVisible();

  // Sent as it is, the chat starts in the folder and asks nothing of its repository.
  await composer(page).fill('Hello');
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(1);
  expect(await calls(page, 'create')).toEqual([]);
  expect(await calls(page, 'switch')).toEqual([]);
  expect((await requests(page))[0].location?.path).toBe(studio);
});

test('short of room, the toolbar shows short names whole and the start of long ones, and the composer keeps its tools', async ({
  page,
}) => {
  await open(page, {
    ...repository,
    current: 'feature/a-name-with-no-room',
    branches: [{ name: 'feature/a-name-with-no-room' }, ...repository.branches],
  });
  await expect(branch(page)).toHaveAttribute('title', 'Branch · feature/a-name-with-no-room');
  await page.evaluate(() => {
    const workspace = JSON.parse(localStorage.getItem('test-workspace')!);
    workspace.fleet.computers[0].name = 'DESKTOP-WITH-A-NAME-OF-ITS-OWN';
    localStorage.setItem('test-workspace', JSON.stringify(workspace));
  });
  await page.reload();
  await chooseTestFolder(page);
  const named = (name: string) =>
    page
      .getByRole('combobox', { name, exact: true })
      .locator('.selected-name')
      .evaluate((text) => ({
        whole: text.scrollWidth <= text.clientWidth,
        width: text.clientWidth,
      }));
  // Every control of the composer's row stays inside the composer, wrapping when it must.
  const inside = () =>
    page.locator('.composer').evaluate((composer) => {
      const box = composer.getBoundingClientRect();
      return [...composer.querySelectorAll('.composer-bottom button')].every((button) => {
        const { left, right, width } = button.getBoundingClientRect();
        return !width || (left >= box.left && right <= box.right);
      });
    });
  const shown = async (width: number) => {
    await page.setViewportSize({ width, height: 900 });
    for (const name of ['Folder', 'Agent', 'Reasoning'])
      await expect.poll(async () => (await named(name)).whole, name).toBe(true);
    const computer = await named('Computer');
    expect(computer.whole).toBe(false);
    expect(computer.width).toBeGreaterThan(50);
    expect(await inside()).toBe(true);
  };
  await shown(1000);
  await startApart(page, 'Rename every one of those variables');
  await shown(1280);
  // A phone's composer has no room for a chat's worktree.
  const mark = composerRow(page).getByRole('img', { name: /^Worktree · / });
  await expect(mark).toBeVisible();
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(mark).toBeHidden();
  expect(await inside()).toBe(true);
});

test("the composer's tools are icons alone but for what Build/Plan, Model and Reasoning hold", async ({
  page,
}) => {
  await open(page);
  // In the row's order: Branch is the last of them.
  const tools = [
    ['button', 'Fast mode', 'Fast mode · 2x speed, increased usage'],
    ['button', 'Compare', 'Compare'],
    ['button', 'Attach images', 'Attach images'],
    ['button', 'Templates', 'Templates'],
    ['combobox', 'Branch', 'Branch · main'],
  ] as const;
  const sizes = () =>
    Promise.all(
      tools.map(async ([role, name]) => {
        const box = (await composerRow(page).getByRole(role, { name, exact: true }).boundingBox())!;
        return [box.width, box.height];
      }),
    );
  for (const [role, name, title] of tools) {
    const tool = composerRow(page).getByRole(role, { name, exact: true });
    await expect(tool).toHaveAttribute('title', title);
    await expect(tool.locator('svg')).toHaveCount(1);
    // Branch keeps its value for assistive technology, in a name drawn nowhere.
    if (role === 'combobox') await expect(tool.locator('.selected-name')).toHaveCSS('clip-path', 'inset(50%)');
    else expect(await tool.evaluate((element) => (element as HTMLElement).innerText.trim())).toBe('');
  }
  for (const name of ['Mode', 'Model', 'Reasoning'])
    await expect(
      composerRow(page).getByRole('combobox', { name, exact: true }).locator('.selected-name'),
    ).toHaveCSS('clip-path', 'none');
  await expect(composerRow(page).getByRole('combobox', { name: 'Mode', exact: true })).toHaveText(
    /Build/,
  );
  expect(await sizes()).toEqual(tools.map(() => [32, 32]));
  const lefts = await Promise.all(
    tools.map(
      async ([role, name]) =>
        (await composerRow(page).getByRole(role, { name, exact: true }).boundingBox())!.x,
    ),
  );
  expect(lefts).toEqual([...lefts].sort((a, b) => a - b));
  // A phone's share one line, as high as its send button is and as wide as one another, and what
  // Build/Plan, Model and Reasoning hold is told by their icons there (composer-pickers.spec.ts).
  await page.setViewportSize({ width: 390, height: 844 });
  await expect.poll(async () => (await sizes()).map(([, height]) => height)).toEqual(tools.map(() => 44));
  const wide = (await sizes()).map(([width]) => width);
  expect(Math.max(...wide) - Math.min(...wide)).toBeLessThan(1);
  expect(wide[0]).toBeGreaterThan(30);
  expect(await send(page).boundingBox()).toMatchObject({ width: 44, height: 44 });
  for (const name of ['Mode', 'Model', 'Reasoning'])
    await expect(
      composerRow(page).getByRole('combobox', { name, exact: true }).locator('.selected-name'),
    ).toHaveCSS('clip-path', 'inset(50%)');
});

test("the keys go through the branch's popover into Worktree and on", async ({ page }) => {
  await open(page);
  await branch(page).focus();
  await page.keyboard.press('Enter');
  const search = page.getByRole('searchbox', { name: 'Find a branch' });
  await expect(search).toBeFocused();
  // Tab goes from the field to Worktree, which Space chooses, and back.
  await page.keyboard.press('Tab');
  await expect(worktree(page)).toBeFocused();
  await page.keyboard.press('Space');
  await expect(worktree(page)).toBeChecked();
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from main');
  await page.keyboard.press('Shift+Tab');
  await expect(search).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(worktree(page)).toBeFocused();
  // Escape closes the popover onto its button, and Tab from Worktree goes on past it.
  await page.keyboard.press('Escape');
  await expect(search).toHaveCount(0);
  await expect(branch(page)).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(search).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(worktree(page)).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(worktree(page)).toHaveCount(0);
  await expect(
    composerRow(page).getByRole('combobox', { name: 'Model', exact: true }),
  ).toBeFocused();
  await expect(branch(page)).toHaveAttribute('title', 'Worktree from main');
});

test('Enter on Worktree leaves the message being written alone @webkit', async ({ page }) => {
  await open(page);
  await composer(page).fill('Fix the login');
  await branch(page).click();
  await worktree(page).focus();
  await page.keyboard.press('Enter');
  await page.keyboard.press('Space');
  await expect(worktree(page)).toBeChecked();
  await page.keyboard.press('Escape');
  await expect(worktree(page)).toHaveCount(0);
  await expect(composer(page)).toHaveValue('Fix the login');
  expect(await requests(page)).toEqual([]);
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(1);
});

test('the branch is found by typing', async ({ page }) => {
  await open(page, {
    ...repository,
    branches: [
      ...repository.branches,
      ...Array.from({ length: 450 }, (_, i) => ({ name: `topic-${i}` })),
    ],
  });
  await branch(page).click();
  const search = page.getByRole('searchbox', { name: 'Find a branch' });
  await expect(search).toBeFocused();
  const options = page.getByRole('option');
  // The folder's own branch first, then the rest as they were last committed to.
  await expect(options.nth(0)).toHaveText(/main\s*Current/);
  await expect(options.nth(1)).toHaveText(/feature\/search\s*origin/);
  await expect(options.nth(3)).toHaveText(/fix-login\s*Worktree/);
  await picture(page, 'branches');
  // A long list is drawn as it is scrolled.
  await expect(options).toHaveCount(200);
  await page.getByRole('listbox').evaluate((list) => (list.scrollTop = list.scrollHeight));
  await expect(options).toHaveCount(400);

  await search.fill('IC-44');
  await expect(options).toHaveCount(11);
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await expect(search).toHaveCount(0);
  await expect(branch(page)).toHaveAttribute('title', 'Branch · topic-441');
  await expect(branch(page)).toBeFocused();

  // Typing on the closed picker opens it with what was typed.
  await page.keyboard.type('dev');
  await expect(search).toHaveValue('dev');
  await expect(options).toHaveCount(1);
  await page.keyboard.press('Escape');
  await expect(search).toHaveCount(0);
  await expect(branch(page)).toBeFocused();
  await expect(branch(page)).toHaveAttribute('title', 'Branch · topic-441');
  await branch(page).click();
  await search.fill('nothing like it');
  await expect(page.getByText('No branches')).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(search).toBeVisible();
  // A press elsewhere closes it. The list opens above the composer's row, over the message.
  await page.getByText('A conversation with Codex').click();
  await expect(search).toHaveCount(0);
  await composer(page).click();
  await expect(composer(page)).toBeFocused();
});

test('deleting a chat removes its worktree, once its work was named', async ({ page }) => {
  await open(page);
  const { conversationId } = await startApart(page, 'Fix the parser');
  await keep(page, 'test-held', { files: 3, commits: 0, kept: true, mark: '3-0' });
  const remove = async () => {
    await rows(page).first().click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Delete conversation', exact: true }).click();
  };
  const dialog = page.getByRole('alertdialog');
  await hold(page, 'inspect');
  await remove();
  const confirm = dialog.getByRole('button', { name: 'Delete conversation', exact: true });
  await expect(dialog).toContainText('Checking its worktree…');
  await expect(confirm).toBeDisabled();
  await release(page);
  await expect(dialog).toContainText(
    'Its worktree will be removed, with 3 uncommitted files. Its branch is kept.',
  );
  await picture(page, 'delete');
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  expect(await calls(page, 'remove')).toEqual([]);

  await remove();
  await confirm.click();
  await expect(rows(page)).toHaveCount(0);
  await expect.poll(async () => (await calls(page, 'remove')).length).toBe(1);
  expect(await calls(page, 'remove')).toEqual([
    expect.objectContaining({ id: conversationId, discard: true, forget: true, told: '3-0' }),
  ]);

  // One that cannot be read is kept when it holds work.
  await startApart(page, 'Fix the lexer');
  await keep(page, 'test-repository-errors', {
    inspect: 'The computer is offline.',
    remove: 'It holds work that is not committed.',
  });
  await remove();
  await expect(confirm).toBeEnabled();
  await expect(dialog).not.toContainText('worktree');
  await confirm.click();
  await expect(rows(page)).toHaveCount(0);
  await expect(
    page.getByText(
      'The worktree of “Fix the lexer” was kept: It holds work that is not committed.',
    ),
  ).toBeVisible();
  expect((await calls(page, 'remove')).at(-1)).toMatchObject({ discard: false, forget: true });
});

test('a deletion asks again where the worktree holds more than it told', async ({ page }) => {
  await open(page);
  let count = 0;
  // Its reply writes something until it is stopped, or was over by then, which this page had not
  // heard. Or its computer could not say at first what the worktree holds.
  for (const how of ['stopped', 'over', 'unread']) {
    await startApart(page, `Fix the parser ${count}`);
    await composer(page).fill('More');
    await send(page).click();
    await expect.poll(async () => (await requests(page)).length).toBe(2 * ++count);
    const { runId } = (await requests(page)).at(-1)!;
    await keep(page, 'test-held', { files: 0, commits: 0, kept: false, mark: '0-0' });
    if (how === 'over')
      await page.evaluate((runId) => {
        const run = (window as any).capabilityRuns[runId];
        const finish = run.finish;
        run.finish = () => finish('complete');
      }, runId);
    if (how === 'unread')
      await keep(page, 'test-repository-errors', { inspect: 'The computer is offline.' });
    await rows(page).first().click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Delete conversation', exact: true }).click();
    const dialog = page.getByRole('alertdialog');
    const confirm = dialog.getByRole('button', { name: 'Delete conversation', exact: true });
    await expect(dialog).toContainText('Its running reply will be stopped first.');
    if (how === 'unread') await expect(dialog).not.toContainText('worktree');
    else await expect(dialog).toContainText('Its worktree will be removed.');
    await keep(page, 'test-repository-errors', {});
    await keep(page, 'test-held', { files: 2, commits: 0, kept: false, mark: '2-0' });
    await confirm.click();
    await expect(dialog.getByRole('alert')).toHaveText(
      'Its worktree holds more than when you were asked.',
    );
    await expect(dialog).toContainText('Its worktree will be removed, with 2 uncommitted files.');
    await expect(dialog).not.toContainText('Its running reply will be stopped first.');
    await expect(rows(page)).toHaveCount(1);
    expect((await calls(page, 'remove')).length).toBe(count - 1);
    // Something goes on writing there. It asks no third time, and goes by what was told.
    await keep(page, 'test-held', { files: 3, commits: 0, kept: false, mark: '3-0' });
    await confirm.click();
    await expect(rows(page)).toHaveCount(0);
    await expect.poll(async () => (await calls(page, 'remove')).length).toBe(count);
    const asked = (await calls(page, 'remove')).at(-1);
    expect(asked).toMatchObject({ discard: true, forget: true, told: '2-0' });
  }
});

test('chats that share a worktree keep it until the last of them is deleted', async ({ page }) => {
  await open(page);
  const { conversationId } = await startApart(page, 'Fix the parser');
  await rows(page).first().click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Fork conversation' }).click();
  await expect(rows(page)).toHaveCount(2);
  const [a, b] = (await saved(page)).conversations;
  expect(a.worktree).toEqual(b.worktree);
  const dialog = page.getByRole('alertdialog');
  const remove = async () => {
    await rows(page).first().click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Delete conversation', exact: true }).click();
  };
  await remove();
  await expect(dialog).toBeVisible();
  await expect(dialog).not.toContainText('worktree');
  await dialog.getByRole('button', { name: 'Delete conversation', exact: true }).click();
  await expect(rows(page)).toHaveCount(1);
  expect(await calls(page, 'inspect')).toEqual([]);
  expect(await calls(page, 'remove')).toEqual([]);
  await remove();
  await expect(dialog).toContainText('Its worktree will be removed.');
  await dialog.getByRole('button', { name: 'Delete conversation', exact: true }).click();
  await expect(rows(page)).toHaveCount(0);
  await expect.poll(async () => (await calls(page, 'remove')).length).toBe(1);
  expect(await calls(page, 'remove')).toEqual([
    expect.objectContaining({ id: conversationId, discard: false, forget: true }),
  ]);
});

test('a chat its agent starts works in its worktree, which goes with the two', async ({ page }) => {
  await open(page);
  await startApart(page, 'Fix the parser');
  await composer(page).fill('Have it reviewed.');
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(2);
  const mine = (await requests(page))[1];
  await page.evaluate((call) => (window as any).emitTauriEvent('studio-workflow-call', call), {
    id: crypto.randomUUID(),
    runId: mine.runId,
    conversationId: mine.conversationId,
    connectionId: null,
    tool: 'chat_start',
    input: { title: 'Review of the diff', message: 'Review the diff.' },
    mission: null,
  });
  await expect.poll(async () => (await requests(page)).length).toBe(3);
  const review = (await requests(page))[2];
  expect(review.location?.path).toBe(mine.location?.path);
  const chats = (await saved(page)).conversations as any[];
  const of = (id: string) => chats.find((c) => c.id === id);
  expect(of(review.conversationId).worktree).toEqual(of(mine.conversationId).worktree);
  await page.evaluate((runId) => (window as any).capabilityRuns[runId].finish('cancelled'), review.runId);
  await finish(page, mine.runId);
  const sub = page.locator('#conversation-panel-active .subchat-item');
  await expect(rows(page).first().locator('.conversation-running')).toHaveCount(0);
  // It ended, so it has a row while it is on screen alone.
  await expect(sub).toHaveCount(0);
  await page.getByRole('combobox', { name: 'Sub-chats', exact: true }).click();
  await page.getByRole('option', { name: /^Review of the diff, Stopped/ }).click();
  await expect(sub).toBeVisible();
  const dialog = page.getByRole('alertdialog');
  const confirm = dialog.getByRole('button', { name: 'Delete conversation', exact: true });
  const remove = async (row: ReturnType<typeof rows>) => {
    await row.first().click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Delete conversation', exact: true }).click();
  };
  // By itself the started one leaves the worktree to the other.
  await remove(sub);
  await expect(dialog).not.toContainText('worktree');
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  // The two take it along, with the work it holds named first.
  await keep(page, 'test-held', { files: 3, commits: 0, kept: false });
  await remove(rows(page));
  await expect(dialog).toContainText('Its sub-chat goes with it.');
  await expect(dialog).toContainText('Its worktree will be removed, with 3 uncommitted files.');
  await confirm.click();
  await expect(rows(page)).toHaveCount(0);
  await expect.poll(async () => (await calls(page, 'remove')).length).toBe(1);
  expect((await calls(page, 'remove'))[0]).toMatchObject({
    id: mine.conversationId,
    discard: true,
    forget: true,
  });
});

test('a worktree is removed while its chat stays', async ({ page }) => {
  await open(page);
  await startApart(page, 'Fix the parser');
  const item = page.getByRole('menuitem', { name: 'Remove worktree' });
  // Not under a reply that runs in it.
  await composer(page).fill('More');
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(2);
  await rows(page).first().click({ button: 'right' });
  await expect(item).toBeDisabled();
  await page.keyboard.press('Escape');
  const { runId } = (await requests(page))[1];
  await page.evaluate(
    (runId) =>
      (window as any).capabilityRuns[runId].emit({
        kind: 'usage',
        revision: 1,
        contextInput: 250_000,
        cache: { at: new Date().toISOString(), ttl: 3600 },
      }),
    runId,
  );
  await finish(page, runId);
  await expect(page.getByTestId('message').last()).toHaveAttribute('data-status', 'complete');
  const usage = async () => (await saved(page)).conversations[0].messages.at(-1).usage;
  await expect.poll(async () => (await usage())?.cache?.ttl).toBe(3600);

  await keep(page, 'test-held', { files: 1, commits: 2, kept: true, mark: '1-0' });
  await rows(page).first().click({ button: 'right' });
  await item.click();
  const dialog = page.getByRole('dialog', { name: 'Remove worktree' });
  await expect(dialog).toContainText('1 uncommitted file and 2 commits on no branch will be lost.');
  await expect(dialog).toContainText('agent-studio/fix-the-parser-');
  await picture(page, 'remove');
  await keep(page, 'test-repository-errors', { remove: 'Something still uses it.' });
  await dialog.getByRole('button', { name: 'Remove', exact: true }).click();
  await expect(dialog.getByRole('alert').filter({ hasText: 'Something still uses it.' })).toBeVisible();
  await keep(page, 'test-repository-errors', {});
  await dialog.getByRole('button', { name: 'Remove', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  const removed = { discard: true, forget: false, told: '1-0' };
  expect((await calls(page, 'remove')).at(-1)).toMatchObject(removed);
  // The chat stays, to go on in it.
  await expect(rows(page)).toHaveCount(1);
  const [chat] = (await saved(page)).conversations;
  expect(chat.worktree.folder).toBe(studio);
  // Nothing compacts it while it is idle, which would make the worktree again.
  await expect.poll(usage).toEqual(expect.not.objectContaining({ cache: expect.anything() }));
  expect((await usage()).contextInput).toBe(250_000);

  // A chat that works in the folder itself has none to remove.
  await page.getByRole('button', { name: 'New conversation in studio' }).click();
  await chooseWorktree(page, false);
  await composer(page).fill('In the folder');
  await send(page).click();
  await expect(rows(page)).toHaveCount(2);
  await rows(page).filter({ hasText: 'In the folder' }).click({ button: 'right' });
  await expect(page.getByRole('menuitem', { name: 'Fork conversation' })).toBeVisible();
  await expect(item).toHaveCount(0);
});

test('files named in the folder are the ones of the worktree', async ({ page }) => {
  await open(page);
  await chooseWorktree(page);
  await composer(page).pressSequentially('Read @src');
  await page.getByRole('option', { name: 'src/other.ts' }).click();
  await send(page).click();
  await expect.poll(async () => (await requests(page)).length).toBe(1);
  const [chat] = (await saved(page)).conversations;
  expect(chat.messages[0].mentions).toEqual([
    expect.objectContaining({ path: `${chat.location.path}/src/other.ts` }),
  ]);
});

test('the app starts by naming the folders its chats work in', async ({ page }) => {
  await open(page);
  await startApart(page, 'Fix the parser');
  await page.reload();
  await expect(composer(page)).toBeVisible();
  const [chat] = (await saved(page)).conversations;
  await expect
    .poll(() => page.evaluate(() => (window as any).prunedWorktrees))
    .toEqual([[chat.location]]);
});

// Each worktree is a whole checkout, so a large repository needs a disk with room for it
// (reported 2026-12-07, when three runs of a 33 GB repository filled C:): Settings → Worktrees
// keeps new ones in a folder of the user's choice.
test('Settings keeps new worktrees in a folder the user chooses', async ({ page }) => {
  await mockDesktop(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const section = page.getByRole('region', { name: 'Worktrees', exact: true });
  const inAppData = 'C:\\Users\\test\\AppData\\Local\\agent-studio\\worktrees';
  await expect(section.getByText(inAppData, { exact: true })).toBeVisible();
  await expect(section.getByRole('button', { name: 'Default', exact: true })).toHaveCount(0);

  // A folder the app refuses keeps the picker open, with the reason.
  await page.evaluate(() =>
    localStorage.setItem('test-worktree-folder-error', 'This folder is in a git repository.'),
  );
  await section.getByRole('button', { name: 'Change', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Choose a folder' });
  const use = dialog.getByRole('button', { name: 'Use this folder', exact: true });
  await expect(use).toBeEnabled();
  await use.click();
  await expect(dialog.getByText('This folder is in a git repository.')).toBeVisible();
  await page.evaluate(() => localStorage.removeItem('test-worktree-folder-error'));

  await dialog
    .getByRole('navigation', { name: 'Current folder' })
    .getByRole('button', { name: 'Projects', exact: true })
    .click();
  await dialog
    .getByRole('list', { name: 'Folders' })
    .getByRole('button', { name: 'archive', exact: true })
    .click();
  await expect(use).toBeEnabled();
  await use.click();
  await expect(dialog).toHaveCount(0);
  // The app keeps them in a folder of its own there.
  await expect(
    section.getByText('C:\\Projects\\archive\\agent-studio-worktrees', { exact: true }),
  ).toBeVisible();
  expect(
    JSON.parse((await page.evaluate(() => localStorage.getItem('test-worktree-folder'))) ?? '{}'),
  ).toMatchObject({ chosen: 'C:\\Projects\\archive' });

  // Default keeps new ones in app data again.
  await section.getByRole('button', { name: 'Default', exact: true }).click();
  await expect(section.getByText(inAppData, { exact: true })).toBeVisible();
  await expect(section.getByRole('button', { name: 'Default', exact: true })).toHaveCount(0);
});
