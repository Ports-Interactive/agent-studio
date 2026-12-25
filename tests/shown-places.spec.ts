import { test, expect, type Locator, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { rgbPng } from './model-fixture';

/** A picture of one colour. */
const flat = (width: number, height: number, colour: [number, number, number]) =>
  Buffer.from(rgbPng(width, height, () => colour)).toString('base64');
const [oak, grass, sky] = [
  flat(96, 64, [60, 140, 50]),
  flat(96, 64, [150, 210, 60]),
  flat(96, 64, [90, 160, 230]),
];

const emit = (page: Page, event: unknown) =>
  page.evaluate((event) => (window as any).emitCapability(event), event);
const runId = (page: Page) =>
  page.evaluate(() => Object.keys((window as any).capabilityRuns)[0] as string);
const call = (id: string, name: string, revision: number, status: string, extra = {}) => ({
  kind: 'tool',
  tool: {
    id: `claude:toolu_${id}`,
    name,
    category: 'tool',
    revision,
    status,
    facts: [],
    sources: [],
    agents: [],
    ...extra,
  },
});
const command = (id: string, line: string, status = 'complete') =>
  call(id, 'Run command', status === 'complete' ? 2 : 1, status, {
    operation: 'command',
    commandRun: true,
    command: line,
  });
/** The agent shows a comparison of two pictures, or one alone, as its CLI reports it. */
function sent(runId: string, id: string, pictures = 2): unknown[] {
  const name = `mcp__agent_studio__${pictures > 1 ? 'compare_files' : 'send_files'}`;
  const group = {
    kind: 'sentfiles',
    sentFiles: {
      id,
      revision: 1,
      runId,
      toolId: `toolu_${id}`,
      caption: `The ${id}`,
      ...(pictures > 1 ? { compare: true } : {}),
      files: Array.from({ length: pictures }, (_, index) => ({
        index,
        name: `${id}-${index}.png`,
        mediaType: 'image/png',
        bytes: 400,
        width: 96,
        height: 64,
      })),
    },
  };
  return [call(id, name, 1, 'running'), group, call(id, name, 2, 'complete')];
}
async function send(page: Page, id: string, pictures = 2) {
  for (const event of sent(await runId(page), id, pictures)) await emit(page, event);
}
const say = (page: Page, id: string, revision: number, text: string) =>
  emit(page, { kind: 'progress', id, revision, text });
const answer = async (page: Page, text: string) => {
  await emit(page, { kind: 'text', text });
  await page.evaluate(() => (window as any).finishCapabilities('complete'));
};
const mark = (id: string) => `<!-- files:${id} -->`;

async function start(page: Page) {
  await mockDesktop(page, 'capabilities');
  await page.addInitScript(
    (pictures) => {
      const images = pictures.map((data) => ({
        mediaType: 'image/png',
        data,
        bytes: 400,
        width: 96,
        height: 64,
      }));
      (window as any).toolOutputs = Object.fromEntries(
        ['oak', 'grass', 'sky'].map((id) => [`toolu_${id}`, { images }]),
      );
    },
    [oak, grass, sky],
  );
  await page.goto('/');
  await chooseTestFolder(page);
  await page.getByLabel('Message', { exact: true }).fill('Match the oak’s crown to the game');
  await page.getByRole('button', { name: 'Send message' }).click();
  await page.waitForFunction(() => typeof (window as any).emitCapability === 'function');
}
const reply = (page: Page) => page.getByTestId('message').last();
const shown = (page: Page, id: string) =>
  reply(page)
    .locator('.sent-files')
    .filter({ hasText: `The ${id}` });
const top = async (locator: Locator) => (await locator.boundingBox())!.y;
/** That these follow one another down the page. */
async function expectInOrder(...parts: Locator[]) {
  for (const part of parts) await expect(part).toBeVisible();
  await expect
    .poll(async () => {
      const tops = await Promise.all(parts.map(top));
      return tops.every((y, at) => !at || y > tops[at - 1]);
    })
    .toBe(true);
}

test('what an agent sends stands in its work where it was sent, and a text of the reply takes it from there @webkit', async ({
  page,
}) => {
  await start(page);
  const words = (text: string) => reply(page).getByText(text);
  await emit(page, command('1', 'crop crown.png'));
  await send(page, 'oak');
  await expect(shown(page, 'oak')).toBeVisible();
  // The work goes on below it.
  await say(page, 'p1', 1, 'The crown reads too dark.');
  await emit(page, command('2', 'cargo run --release', 'running'));
  const running = reply(page).locator('.live-row', { hasText: 'cargo run' });
  await expectInOrder(words('Ran 1 command'), shown(page, 'oak'), words('reads too dark'), running);
  // A text that places it takes it over as it is written, and what follows is written under it.
  await emit(page, command('2', 'cargo run --release'));
  await send(page, 'grass');
  await say(page, 'p2', 1, 'The crown matches now:');
  await expectInOrder(words('reads too dark'), shown(page, 'grass'), words('matches now'));
  await say(page, 'p2', 2, `The crown matches now:\n\n${mark('oak')}`);
  await expectInOrder(words('reads too dark'), words('matches now'), shown(page, 'oak'));
  await say(page, 'p2', 3, `The crown matches now:\n\n${mark('oak')}\n\nNext, the trunk.`);
  await emit(page, command('3', 'cargo test', 'running'));
  await expectInOrder(
    shown(page, 'grass'),
    words('matches now'),
    shown(page, 'oak'),
    words('Next, the trunk'),
    reply(page).locator('.live-row', { hasText: 'cargo test' }),
  );
  await expect(shown(page, 'oak')).toHaveCount(1);

  // The answer shows what it places and what was sent right before it. The rest is in its work.
  await emit(page, command('3', 'cargo test'));
  await send(page, 'sky');
  await say(page, 'p3', 1, 'The oak is done.');
  await answer(page, 'The oak is done.');
  await expect(shown(page, 'sky')).toBeVisible();
  await expect(shown(page, 'oak')).toBeHidden();
  await expect(shown(page, 'grass')).toBeHidden();
  await expectInOrder(words('Work history'), words('The oak is done'), shown(page, 'sky'));
  await reply(page).locator('.activity-summary > summary').click();
  await expectInOrder(
    words('reads too dark'),
    shown(page, 'grass'),
    words('matches now'),
    shown(page, 'oak'),
    words('Next, the trunk'),
    words('The oak is done'),
    shown(page, 'sky'),
  );

  // So does a window opened later, which draws each at its place at once.
  await page.reload();
  await page.getByRole('tab', { name: /^History/ }).click();
  await page.locator('.conversation-item').first().click();
  await expect(shown(page, 'sky')).toBeVisible();
  await expect(shown(page, 'oak')).toHaveCount(0);
  await reply(page).locator('.activity-summary > summary').click();
  await expectInOrder(shown(page, 'grass'), words('matches now'), shown(page, 'oak'));
});

test('a picture keeps what its reader does with it as the reply takes it from place to place @webkit', async ({
  page,
}) => {
  await start(page);
  await send(page, 'oak');
  await send(page, 'grass');
  const synced = shown(page, 'oak').getByRole('radio', { name: 'Synced' });
  await expect(synced).toBeChecked();
  await shown(page, 'oak').getByRole('radio', { name: 'Free' }).click();
  await shown(page, 'oak').getByRole('button', { name: 'Expand comparison' }).click();
  const viewer = page.getByRole('dialog', { name: 'Comparison preview' });
  await expect(viewer).toBeVisible();
  await expect(viewer.getByText('1 of 2')).toBeVisible();
  const zoom = viewer.getByRole('button', { name: 'Zoom in' });
  await zoom.click();
  const drawn = () =>
    viewer
      .locator('img')
      .first()
      .evaluate((image: HTMLElement) => image.style.transform);
  await expect.poll(drawn).toContain('scale(');
  const zoomed = await drawn();
  // Another call goes on below it, a comment and then the answer take it over, the reply ends.
  const stays = async () => {
    await expect(viewer).toBeVisible();
    await expect(viewer.getByRole('radio', { name: 'Free' })).toBeChecked();
    expect(await drawn()).toBe(zoomed);
  };
  await emit(page, command('1', 'cargo run', 'running'));
  await stays();
  await emit(page, command('1', 'cargo run'));
  await say(page, 'p1', 1, `Both of them:\n\n${mark('oak')}`);
  await stays();
  await answer(page, `Both of them:\n\n${mark('oak')}`);
  await expect(reply(page).getByText('Work history')).toBeVisible();
  await stays();
  await page.keyboard.press('Escape');
  await expect(viewer).toHaveCount(0);
  await expect(shown(page, 'oak').getByRole('radio', { name: 'Free' })).toBeChecked();
  await expectInOrder(reply(page).getByText('Both of them'), shown(page, 'oak'));
});

test('a picture far above loads once a text brings it into view @webkit', async ({ page }) => {
  await start(page);
  const run = await runId(page);
  // Far above the end by the time the chat is drawn, so that nothing of them is read yet.
  const steps = Array.from({ length: 60 }, (_, step) => ({
    kind: 'progress',
    id: `p${step}`,
    revision: 1,
    text: `Step ${step} takes a line of its own to tell.`,
  }));
  await page.evaluate(
    (events) => events.forEach((event) => (window as any).emitCapability(event)),
    [...sent(run, 'oak'), ...sent(run, 'sky', 1), ...steps],
  );
  await expect(reply(page).getByText('Step 59')).toBeInViewport();
  await expect(shown(page, 'oak')).toBeAttached();
  await page.waitForTimeout(300);
  await expect(reply(page).locator('.sent-files img')).toHaveCount(0);
  await say(page, 'last', 1, `Both:\n\n${mark('oak')}\n\n${mark('sky')}`);
  await expectInOrder(reply(page).getByText('Both:'), shown(page, 'oak'), shown(page, 'sky'));
  await expect(shown(page, 'oak').locator('img')).toHaveCount(2);
  await expect(shown(page, 'sky').locator('img')).toHaveCount(1);
});

test('one that folds away with the work while it is open stays open until its reader closes it', async ({
  page,
}) => {
  await start(page);
  await send(page, 'oak');
  await shown(page, 'oak').getByRole('button', { name: 'Expand comparison' }).click();
  const viewer = page.getByRole('dialog', { name: 'Comparison preview' });
  await say(page, 'p1', 1, 'The crown reads too dark.');
  await emit(page, command('1', 'cargo run'));
  await answer(page, 'The crown matches now.');
  await expect(reply(page).getByText('Work history')).toBeVisible();
  await expect(viewer).toBeVisible();
  await expect(viewer.getByRole('button', { name: 'Next file' })).toHaveCount(0);
  await viewer.getByRole('button', { name: 'Close comparison preview' }).click();
  await expect(viewer).toHaveCount(0);
  await expect(shown(page, 'oak')).toHaveCount(0);
  await reply(page).locator('.activity-summary > summary').click();
  await expect(shown(page, 'oak')).toBeVisible();
});

test('a reply that ends with a short word keeps the report that shows its pictures in sight', async ({
  page,
}) => {
  await start(page);
  await send(page, 'oak');
  await say(page, 'p1', 1, `The oak is committed and still uploading:\n\n${mark('oak')}`);
  await emit(page, command('1', 'git push', 'running'));
  await expect(shown(page, 'oak')).toBeVisible();
  await emit(page, command('1', 'git push'));
  await say(page, 'p2', 1, 'The oak is on GitHub now.');
  await answer(page, 'The oak is on GitHub now.');
  await expectInOrder(
    reply(page).getByText('Work history').first(),
    reply(page).getByText('committed and still uploading'),
    shown(page, 'oak'),
    reply(page).getByText('Work history').nth(1),
    reply(page).getByText('on GitHub now'),
  );
});

test('a visual stands where it was drawn while the reply goes on', async ({ page }) => {
  await start(page);
  await emit(page, call('chart', 'mcp__agent_studio__visualize', 1, 'running'));
  await emit(page, {
    kind: 'visualization',
    visualization: { id: 'chart', revision: 1, title: 'Frame times', source: '<p>16.6 ms</p>' },
  });
  await emit(page, call('chart', 'mcp__agent_studio__visualize', 2, 'complete'));
  await emit(page, command('1', 'cargo bench', 'running'));
  const visual = reply(page).getByRole('region', { name: 'Frame times' });
  await expectInOrder(visual, reply(page).locator('.live-row', { hasText: 'cargo bench' }));
  await answer(page, 'It holds 60 fps.\n\n<!-- visualize:chart -->\n\nOn both cards.');
  await expectInOrder(
    reply(page).getByText('It holds 60 fps'),
    visual,
    reply(page).getByText('On both cards'),
  );
});
