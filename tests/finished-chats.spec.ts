import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { atWork, stands as rowStands, yours } from './row-helper';

const row = (page: Page, title: string) =>
  page.locator('.conversation-item').filter({ hasText: title });
const dot = (page: Page, title: string) => row(page, title).locator('.conversation-finished');
const heldRuns = (page: Page) =>
  page.evaluate(() =>
    Object.entries((window as any).capabilityRuns ?? {}).map(([runId, run]: [string, any]) => ({
      runId,
      conversationId: run.conversationId as string,
    })),
  );
const finish = (page: Page, runId: string, status = 'complete') =>
  page.evaluate(
    ({ runId, status }) => (window as any).capabilityRuns[runId].finish(status),
    { runId, status },
  );

test('a chat that finishes out of sight keeps a blue dot until it is opened', async ({ page }) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
  const composer = page.getByRole('textbox', { name: 'Message', exact: true });
  const send = page.getByRole('button', { name: 'Send message', exact: true });
  await composer.fill('First task');
  await send.click();
  await expect.poll(() => heldRuns(page).then((runs) => runs.length)).toBe(1);
  const [first] = await heldRuns(page);

  // A second conversation takes the reader's attention while the first one replies.
  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  await chooseTestFolder(page);
  await composer.fill('Second task');
  await send.click();
  await expect.poll(() => heldRuns(page).then((runs) => runs.length)).toBe(2);
  const second = (await heldRuns(page)).find((run) => run.runId !== first.runId)!;

  await finish(page, first.runId);
  await expect(dot(page, 'First task')).toBeVisible();
  // A small blue circle at the end of its row, after its title, drawn in the theme's own color of
  // news, as its row is.
  const mark = await page.evaluate(() => {
    const probe = document.createElement('span');
    probe.style.color = 'var(--info)';
    document.body.append(probe);
    const info = getComputedStyle(probe).color;
    probe.remove();
    const dot = document.querySelector('.conversation-finished')!;
    const style = getComputedStyle(dot);
    const title = dot.closest('.conversation-item')!.querySelector(':scope > span')!;
    return {
      width: parseFloat(style.width),
      height: parseFloat(style.height),
      background: style.backgroundColor,
      info,
      after: dot.getBoundingClientRect().left >= title.getBoundingClientRect().right,
      last: !dot.nextElementSibling,
    };
  });
  expect(mark.width).toBe(mark.height);
  expect(mark.width).toBeLessThan(10);
  expect(mark.background).toBe(mark.info);
  expect(mark.after).toBe(true);
  expect(mark.last).toBe(true);

  // The chat being read is never marked, however its own reply ends.
  await finish(page, second.runId, 'cancelled');
  await expect(dot(page, 'Second task')).toHaveCount(0);
  await expect(dot(page, 'First task')).toBeVisible();
  await expect(page.getByRole('button', { name: 'First task, new reply' })).toBeVisible();

  // Opening the chat reads it; other chats keep their own marks.
  await row(page, 'First task').click();
  await expect(dot(page, 'First task')).toHaveCount(0);
  await expect(page.locator('.conversation-finished')).toHaveCount(0);
});

test('a reply finishing behind Settings marks its chat, and returning to it clears the mark', async ({
  page,
}) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
  const composer = page.getByRole('textbox', { name: 'Message', exact: true });
  await composer.fill('Release checklist');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect.poll(() => heldRuns(page).then((runs) => runs.length)).toBe(1);
  const [reply] = await heldRuns(page);

  const settings = page.getByRole('button', { name: 'Settings', exact: true });
  await settings.click();
  await finish(page, reply.runId);
  await expect(dot(page, 'Release checklist')).toBeVisible();

  await settings.click();
  await expect(dot(page, 'Release checklist')).toHaveCount(0);

  // Marks belong to this session: a restored workspace is read history, however it ended.
  await page.reload();
  await expect(page.getByRole('tab', { name: /^History/ })).toBeVisible();
  await expect(page.locator('.conversation-finished')).toHaveCount(0);
});

const stands = (page: Page, title: string) => rowStands(row(page, title));

test('a chat steps back in grey while it works, and stands out in white once it is your turn @webkit', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  const composer = page.getByRole('textbox', { name: 'Message', exact: true });
  const runs: string[] = [];
  for (const task of ['Asks', 'Fails', 'Ends', 'Goes on', 'Open']) {
    if (runs.length)
      await page.getByRole('button', { name: 'New conversation', exact: true }).click();
    await chooseTestFolder(page);
    await composer.fill(`${task} task`);
    await page.getByRole('button', { name: 'Send message', exact: true }).click();
    await expect.poll(() => heldRuns(page).then((held) => held.length)).toBe(runs.length + 1);
    runs.push((await heldRuns(page)).find((run) => !runs.includes(run.runId))!.runId);
  }
  const [asks, fails, ends] = runs;
  for (const task of ['Asks', 'Fails', 'Ends', 'Goes on'])
    expect(await stands(page, `${task} task`), task).toEqual(atWork);
  // The open one is a little brighter, on its own ground.
  expect(await stands(page, 'Open task')).toEqual({ ...atWork, name: '--text-secondary' });

  const id = crypto.randomUUID();
  const question = (revision: number, status: string) =>
    page.evaluate(
      ({ runId, id, revision, status }) => {
        const questions = [
          { id: 'color', header: 'Color', question: 'Which?', multiSelect: false, options: [] },
        ];
        const answers = [{ id: 'color', values: ['Blue'] }];
        const answered = status === 'answered' && {
          response: { requestId: id, answers, skipped: false },
        };
        const question = { id, revision, status, questions, ...answered };
        (window as any).capabilityRuns[runId].emit({ kind: 'question', question });
      },
      { runId: asks, id, revision, status },
    );
  await question(1, 'pending');
  await finish(page, fails, 'error');
  await finish(page, ends);
  await expect(dot(page, 'Ends task')).toBeVisible();
  await expect(row(page, 'Asks task').locator('.conversation-waiting')).toBeVisible();
  expect(await stands(page, 'Ends task')).toEqual({ ...yours, ground: '--info-soft' });
  expect(await stands(page, 'Fails task')).toEqual({ ...yours, ground: '--danger-soft' });
  expect(await stands(page, 'Asks task')).toEqual({ ...yours, ground: '--warning-soft' });
  expect(await stands(page, 'Goes on task')).toEqual(atWork);
  // Once seen it is white still, and has no color of its own.
  await row(page, 'Ends task').click();
  expect(await stands(page, 'Ends task')).toEqual(yours);
  expect(await stands(page, 'Open task')).toEqual(atWork);
  await row(page, 'Open task').click();
  expect(await stands(page, 'Ends task')).toEqual(yours);
  // It steps back as it runs again, and so does one that has its answer.
  await question(2, 'answered');
  await expect(row(page, 'Asks task').locator('.conversation-waiting')).toHaveCount(0);
  expect(await stands(page, 'Asks task')).toEqual(atWork);
  await row(page, 'Ends task').click();
  await composer.fill('And another thing');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect.poll(() => heldRuns(page).then((held) => held.length)).toBe(runs.length + 1);
  await row(page, 'Open task').click();
  expect(await stands(page, 'Ends task')).toEqual(atWork);

  // All of it is this device's to choose.
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const grey = page.getByRole('radiogroup', { name: 'Grey at work', exact: true });
  await expect(grey.getByRole('radio', { name: 'A lot', exact: true })).toBeChecked();
  await grey.getByRole('radio', { name: 'Medium', exact: true }).click();
  expect(await stands(page, 'Goes on task')).toEqual({ ...atWork, name: '--text-muted' });
  await page.getByRole('checkbox', { name: 'Faded icons at work', exact: true }).uncheck();
  await page.getByRole('checkbox', { name: 'Colored rows', exact: true }).uncheck();
  expect(await stands(page, 'Goes on task')).toEqual({ ...yours, name: '--text-muted' });
  expect(await stands(page, 'Fails task')).toEqual(yours);
  await grey.getByRole('radio', { name: 'Off', exact: true }).click();
  for (const task of ['Goes on', 'Fails', 'Ends'])
    expect((await stands(page, `${task} task`)).name, task).toBe('--text-secondary');
  const saved = () =>
    page.evaluate(() => JSON.parse(localStorage.getItem('agent-studio.appearance') ?? 'null'));
  await expect
    .poll(saved)
    .toEqual({ version: 1, atWork: 'off', fadedIcons: false, colouredRows: false });
  await page.getByRole('button', { name: 'Reset layout', exact: true }).click();
  expect(await stands(page, 'Goes on task')).toEqual(atWork);
  expect(await stands(page, 'Fails task')).toEqual({ ...yours, ground: '--danger-soft' });
});
