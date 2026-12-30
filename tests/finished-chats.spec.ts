import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { asks as asking, atWork, done, failed, read, stands as rowStands } from './row-helper';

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
  page.evaluate(({ runId, status }) => (window as any).capabilityRuns[runId].finish(status), {
    runId,
    status,
  });

test('a chat that finishes out of sight is marked until it is opened', async ({ page }) => {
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
  // A tag at the end of its row, after its title and whole, says since when, in the color of what is
  // finished as the mark on its icon is.
  const tag = await page.evaluate(() => {
    const probe = document.createElement('span');
    probe.style.color = 'var(--row-done)';
    document.body.append(probe);
    const color = getComputedStyle(probe).color;
    probe.remove();
    const end = document.querySelector('.conversation-finished')!;
    const [tag, item] = [end.querySelector('.row-tag')!, end.closest('.conversation-item')!];
    const [box, row] = [tag.getBoundingClientRect(), item.getBoundingClientRect()];
    const title = item.querySelector(':scope > .row-title')!.getBoundingClientRect();
    return {
      says: tag.getAttribute('data-says'),
      // Its words are drawn: the row's text stays its title.
      text: item.textContent,
      colored: getComputedStyle(tag).backgroundColor === color,
      after: box.left >= title.right,
      inside: box.right <= row.right,
      last: !end.nextElementSibling,
    };
  });
  expect(tag).toEqual({
    says: 'now',
    text: 'First task',
    colored: true,
    after: true,
    inside: true,
    last: true,
  });
  await expect(row(page, 'First task')).toHaveAccessibleDescription(/ Finished now$/);
  // The mark on its icon, with the rim of two pixels around that, leaves the name's first letter whole at any size of
  // the text, also one that begins further to the left.
  for (const scale of ['', '1.25', '1.6']) {
    const clear = await row(page, 'First task').evaluate((item, scale) => {
      const root = document.documentElement.style;
      const was = root.getPropertyValue('--control-scale');
      if (scale) root.setProperty('--control-scale', scale);
      const [mark, name] = ['.row-mark', '.row-title'].map((of) =>
        item.querySelector(`:scope > ${of}`)!.getBoundingClientRect(),
      );
      root.setProperty('--control-scale', was);
      return name.left - mark.right;
    }, scale);
    expect(clear, scale).toBeCloseTo(2.5, 1);
  }

  // The chat being read is never marked, however its own reply ends.
  await finish(page, second.runId, 'cancelled');
  await expect(dot(page, 'Second task')).toHaveCount(0);
  await expect(dot(page, 'First task')).toBeVisible();
  await expect(page.getByRole('button', { name: 'First task, new reply' })).toBeVisible();

  // Opening the chat reads it, which leaves its marks hollow; other chats keep their own.
  await expect.poll(() => stands(page, 'First task')).toEqual(done);
  await row(page, 'First task').click();
  await expect(dot(page, 'First task')).toHaveCount(0);
  await expect.poll(() => stands(page, 'First task')).toEqual(read);
  await expect(row(page, 'First task').locator('.row-tag')).toHaveAttribute('data-says', 'now');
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

test('a chat steps back while it works, and stands out once it is your turn @webkit', async ({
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
    await expect.poll(() => stands(page, `${task} task`), task).toEqual(atWork);
  // The open one is brighter, on its own ground.
  await expect.poll(() => stands(page, 'Open task')).toEqual({ ...atWork, name: '--text' });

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
  await expect.poll(() => stands(page, 'Ends task')).toEqual(done);
  await expect.poll(() => stands(page, 'Fails task')).toEqual(failed);
  await expect.poll(() => stands(page, 'Asks task')).toEqual(asking);
  await expect.poll(() => stands(page, 'Goes on task')).toEqual(atWork);
  // Once seen it is as white, and its marks are quieter.
  await row(page, 'Ends task').click();
  await expect.poll(() => stands(page, 'Ends task')).toEqual(read);
  await expect.poll(() => stands(page, 'Open task')).toEqual(atWork);
  await row(page, 'Open task').click();
  await expect.poll(() => stands(page, 'Ends task')).toEqual(read);
  // It steps back as it runs again, and so does one that has its answer.
  await question(2, 'answered');
  await expect(row(page, 'Asks task').locator('.conversation-waiting')).toHaveCount(0);
  await expect.poll(() => stands(page, 'Asks task')).toEqual(atWork);
  await row(page, 'Ends task').click();
  await composer.fill('And another thing');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect.poll(() => heldRuns(page).then((held) => held.length)).toBe(runs.length + 1);
  await row(page, 'Open task').click();
  await expect.poll(() => stands(page, 'Ends task')).toEqual(atWork);

  // All of it is this device's to choose.
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const ways = page.getByRole('group', { name: 'Chats in the list', exact: true });
  const turn = async (of: string, way: string) => {
    const group = ways.getByRole('group', { name: of, exact: true });
    await group.getByRole('button', { name: way, exact: true }).click();
  };
  await turn('At work', 'Grey');
  await turn('At work', 'In its color');
  await turn('At work', 'White');
  await turn('Finished', 'On its icon');
  await turn('Light', 'Strip at the edge');
  await turn('Read', 'The same, quieter');
  await turn('Read', 'Since when');
  // The light still goes over the names of those at work, which are white now.
  await expect.poll(() => stands(page, 'Goes on task')).toEqual({ ...atWork, name: '--text' });
  await expect(row(page, 'Goes on task').locator('.row-sweep')).toHaveCount(1);
  await expect.poll(() => stands(page, 'Fails task')).toEqual({ ...failed, mark: '', lit: false });
  const tag = row(page, 'Fails task').locator('.row-tag');
  await expect(tag).toHaveAttribute('data-says', /^(now|1m ago)$/);
  await expect(tag.locator('b')).toHaveAttribute('data-says', '!');
  await expect.poll(() => stands(page, 'Ends task')).toEqual({ ...atWork, name: '--text' });
  const saved = () =>
    page.evaluate(() => JSON.parse(localStorage.getItem('agent-studio.rows') ?? 'null'));
  await expect.poll(saved).toEqual({
    version: 1,
    ...{ work: ['white', 'sweep'], mark: ['tag'], read: ['time'], light: [] },
  });
  // A whole row at once, back to what they made themselves, and then as it was.
  const template = ways.getByRole('combobox', { name: 'Template', exact: true });
  const choose = async (name: string) => {
    await template.click();
    await page.getByRole('option', { name, exact: true }).click();
    await expect(template).toContainText(name);
  };
  await expect(template).toContainText('Own');
  await choose('As in 2.0.4');
  await expect.poll(() => stands(page, 'Fails task').then((own) => own.mark)).toBe('');
  await expect(row(page, 'Fails task')).toHaveCSS('background-image', /linear-gradient/);
  await expect.poll(() => saved().then((own) => own.own?.ways?.work)).toEqual(['white', 'sweep']);
  await choose('Own');
  await expect.poll(() => stands(page, 'Goes on task')).toEqual({ ...atWork, name: '--text' });
  // The sample stays in sight down to the last of the choices.
  await ways.getByText('Each color', { exact: true }).click();
  const last = ways.getByRole('combobox', { name: 'Failed', exact: true });
  await last.scrollIntoViewIfNeeded();
  const [sample, choice] = [await ways.locator('.sample').boundingBox(), await last.boundingBox()];
  expect(sample!.y).toBeGreaterThanOrEqual(0);
  expect(sample!.y + sample!.height).toBeLessThanOrEqual(choice!.y);
  await page.getByRole('button', { name: 'Reset chats in the list', exact: true }).click();
  await expect.poll(() => stands(page, 'Goes on task')).toEqual(atWork);
  await expect.poll(() => stands(page, 'Fails task')).toEqual(failed);
});
