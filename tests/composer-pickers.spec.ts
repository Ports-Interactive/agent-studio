import { expect, test, type Locator, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { chooseReasoning } from './reasoning-helper';

// The next message's model and reasoning sit in the composer, beside the button that sends it
// (requested 2026-12-07); the toolbar keeps where the chat runs and who answers.

const form = (page: Page) => page.getByRole('form', { name: 'Message composer', exact: true });
const picker = (page: Page, name: string) =>
  form(page).getByRole('combobox', { name, exact: true });
// The button beside them, which stops a running reply while nothing is written.
const send = (page: Page) =>
  form(page).getByRole('button', { name: /^((Send|Queue) message|Stop response)$/ });
const message = (page: Page) => page.getByLabel('Message', { exact: true });
const toolbar = (page: Page) => page.locator('.chat-configuration');

async function pick(page: Page, label: string, name: string) {
  await page.getByRole('combobox', { name: label, exact: true }).click();
  await page.getByRole('option', { name, exact: true }).click();
}
// With `every` tool, the folder is a git repository and the models offer Fast.
async function open(page: Page, longest = 'Fable 5.2', every = false) {
  await mockDesktop(page, 'capabilities');
  await page.addInitScript(
    ({ longest, every }) => {
      if (every)
        localStorage.setItem(
          'test-repository',
          JSON.stringify({
            repository: true,
            current: 'main',
            commit: 'a1b2c3d',
            branches: [{ name: 'main' }],
          }),
        );
      const model = (id: string, name: string) => ({
        id,
        name,
        reasoningLevels: id ? ['low', 'medium', 'high', 'xhigh', 'max'] : [],
        defaultReasoning: '',
        ...(every ? { fastMode: true } : {}),
      });
      localStorage.setItem(
        'test-claude-models',
        JSON.stringify([
          model('', 'CLI default'),
          model('fable', longest),
          model('opus', 'Opus 5.5'),
          model('sonnet', 'Sonnet 5.5'),
        ]),
      );
    },
    { longest, every },
  );
  await page.goto('/');
  await chooseTestFolder(page);
  await pick(page, 'Agent', 'Claude');
  await pick(page, 'Model', 'Opus 5.5');
  await chooseReasoning(page, 'Extra high');
}
// Where the two and the send button are, once checked to stand side by side in that order, as tall
// as one another, inside the composer.
async function besideSend(page: Page) {
  const box = async (each: ReturnType<typeof send>) => (await each.boundingBox())!;
  const model = await box(picker(page, 'Model'));
  const reasoning = await box(picker(page, 'Reasoning'));
  const button = await box(send(page));
  for (const [before, after] of [
    [model, reasoning],
    [reasoning, button],
  ]) {
    const gap = after.x - before.x - before.width;
    expect(gap).toBeGreaterThan(0);
    expect(gap).toBeLessThan(12);
    expect(before.y).toBeCloseTo(after.y, 0);
    expect(before.height).toBeCloseTo(after.height, 0);
  }
  const edge = await box(form(page));
  expect(model.x).toBeGreaterThan(edge.x);
  expect(button.x + button.width).toBeLessThan(edge.x + edge.width);
  return { model, reasoning, button };
}
// Where each of the three begins, in whole pixels, at the widths a chat is used at.
const widths = [1380, 900, 390];
async function places(page: Page, width: number) {
  await page.setViewportSize({ width, height: 900 });
  // A phone's composer rests in an open chat once a message is sent; its field opens it again.
  if (width <= 650) await message(page).focus();
  const { model, reasoning, button } = await besideSend(page);
  return [model, reasoning, button].map(({ x, y }) => [Math.round(x), Math.round(y)]);
}
const whole = (page: Page, name: string) =>
  picker(page, name)
    .locator('.selected-name')
    .evaluate((text) => text.scrollWidth <= text.clientWidth);

test('Model and Reasoning stay beside the send button as replies start and end @webkit', async ({
  page,
}) => {
  await open(page);
  expect(
    await toolbar(page)
      .getByRole('combobox')
      .evaluateAll((all) => all.map((each) => each.getAttribute('aria-label'))),
  ).toEqual(['Computer', 'Folder', 'Agent']);
  const idle = [];
  for (const width of widths) idle.push(await places(page, width));

  // The button becomes Stop where it is and Steer comes before them, so nothing moves under the
  // pointer.
  await message(page).fill('Keep it open');
  await send(page).click();
  const stop = form(page).getByRole('button', { name: 'Stop response', exact: true });
  await expect(stop).toBeVisible();
  const steer = form(page).getByRole('button', { name: 'Steer', exact: true });
  for (const [index, width] of widths.entries())
    await expect.poll(() => places(page, width), `at ${width}px`).toEqual(idle[index]);
  await page.setViewportSize({ width: 1380, height: 900 });
  const running = await besideSend(page);
  expect(running.button).toEqual(await stop.boundingBox());
  const before = (await steer.boundingBox())!;
  expect(before.x + before.width).toBeLessThan(running.model.x);
  // Its word fits beside its icon here (composer-stop.spec.ts tries every width).
  expect(before.width).toBeGreaterThan(2 * before.height);
  // A narrow chat has it on the tools' line and the three on the next.
  await page.setViewportSize({ width: 780, height: 900 });
  const middle = async (each: Locator) => {
    const box = (await each.boundingBox())!;
    return Math.round(box.y + box.height / 2);
  };
  const tools = await middle(form(page).getByRole('button', { name: 'Templates', exact: true }));
  expect(await middle(steer)).toBe(tools);
  expect((await besideSend(page)).model.y).toBeGreaterThan(tools);
  await page.setViewportSize({ width: 1380, height: 900 });

  // Meanwhile they choose for the next message.
  await pick(page, 'Model', 'Sonnet 5.5');
  await chooseReasoning(page, 'Low');
  await expect(page.locator('.next-reply-settings')).toContainText('Sonnet 5.5');
  await expect(page.locator('.next-reply-settings')).toContainText('Low');
  await besideSend(page);
  await page.evaluate(() => {
    const w = window as any;
    w.emitCapability({ kind: 'text', text: 'Done' });
    w.finishCapabilities('complete');
  });
  await expect(stop).toHaveCount(0);
  await besideSend(page);
  await message(page).fill('And again');
  await send(page).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).runRequests.at(-1).agent))
    .toMatchObject({ model: 'sonnet', reasoning: 'low' });
});

test('a comparison adds runs of the model and reasoning chosen there', async ({ page }) => {
  await open(page);
  await form(page).getByRole('button', { name: 'Compare', exact: true }).click();
  const runs = page.getByRole('group', { name: 'Runs', exact: true });
  await expect(runs).toContainText('Opus 5.5 · Extra high');
  await besideSend(page);
  await pick(page, 'Model', 'Sonnet 5.5');
  await chooseReasoning(page, 'High');
  await runs.getByRole('button', { name: 'Sonnet 5.5 · High', exact: true }).click();
  await expect(runs.locator('.compare-choice .choice-label')).toHaveText([
    'Opus 5.5 · Extra high',
    'Sonnet 5.5 · High',
  ]);
  await besideSend(page);
});

// A phone's composer row has one line for everything (requested 2026-12-08: "make the "build" a
// icon only and if possible fit everything into one line").
test('a phone holds the tools, the model, the reasoning and the send button in one line @webkit', async ({
  page,
}) => {
  await open(page, undefined, true);
  // Every control of the row, each reachable by itself: a new chat's six tools are the most.
  const row = () =>
    form(page)
      .locator('.composer-bottom')
      .evaluate((row) => {
        const edge = row.closest('form')!.getBoundingClientRect();
        const boxes = [...row.querySelectorAll('button')].map((b) => b.getBoundingClientRect());
        return {
          lines: new Set(boxes.map((b) => Math.round(b.top + b.height / 2))).size,
          inside: boxes.every((b) => b.left > edge.left && b.right < edge.right),
          apart: boxes.every((b, i) => !i || b.left >= boxes[i - 1].right),
          narrowest: Math.min(...boxes.map((b) => b.width)),
        };
      });
  await expect(form(page).locator('.composer-tools button')).toHaveCount(6);
  for (const width of [430, 390, 375, 360]) {
    await page.setViewportSize({ width, height: 844 });
    const { button } = await besideSend(page);
    expect(button).toMatchObject({ width: 44, height: 44 });
    const held = await row();
    expect(held, `at ${width}px`).toMatchObject({ lines: 1, inside: true, apart: true });
    expect(held.narrowest, `at ${width}px`).toBeGreaterThan(27);
  }
  // Only a phone too small for that wraps, the three together.
  await page.setViewportSize({ width: 320, height: 700 });
  expect(await row()).toMatchObject({ lines: 2, inside: true });
  await besideSend(page);
  // A running reply's Steer fits too.
  await page.setViewportSize({ width: 360, height: 844 });
  await message(page).fill('Go');
  await send(page).click();
  await message(page).fill('And this');
  const steer = form(page).getByRole('button', { name: 'Steer', exact: true });
  await expect(steer).toBeVisible();
  expect(await row()).toMatchObject({ lines: 1, inside: true, apart: true });
  // The model's mark beside it is as high, with the same corners (requested 2026-12-08: "make the
  // model picker be the same height as the steer one").
  const shape = (each: Locator) =>
    each.evaluate((element) => {
      const { y, height } = element.getBoundingClientRect();
      return { y, height, corners: getComputedStyle(element).borderRadius };
    });
  expect(await shape(picker(page, 'Model').locator('.model-mark'))).toEqual(await shape(steer));
  await page.evaluate(() => (window as any).finishCapabilities('complete'));
  await expect(form(page).getByRole('button', { name: 'Send message', exact: true })).toBeVisible();
  expect(await row()).toMatchObject({ lines: 1, inside: true, apart: true });
  await page.screenshot({ path: 'artifacts/composer-one-line.png' });
});

test('a phone tells the mode, the model and the reasoning by their icons @webkit', async ({
  page,
}) => {
  await open(page);
  await page.setViewportSize({ width: 390, height: 844 });
  // The model by its print and version, as the Model list marks it.
  const mark = picker(page, 'Model').locator('.model-mark');
  await expect(mark).toHaveAttribute('data-line', 'opus');
  await expect(mark).toHaveText('5.5');
  await expect(picker(page, 'Model')).toHaveAttribute('title', 'Model · Opus 5.5');
  // The reasoning by a mark for each level, lit up to the one chosen, and by none for Default. The
  // brain stays where it is.
  const marks = picker(page, 'Reasoning').locator('.marks i');
  const brain = () => picker(page, 'Reasoning').locator('svg').boundingBox();
  await expect(marks).toHaveCount(5);
  await expect(marks.and(page.locator('.lit'))).toHaveCount(4);
  await expect(picker(page, 'Reasoning')).toHaveAttribute('title', 'Reasoning · Extra high');
  const place = await brain();
  await chooseReasoning(page, 'Low');
  await expect(marks.and(page.locator('.lit'))).toHaveCount(1);
  await chooseReasoning(page, 'Default');
  await expect(marks).toHaveCount(0);
  expect(await brain()).toEqual(place);
  // Plan lights its icon, as Fast does; Build is the icon alone.
  const mode = picker(page, 'Mode');
  await expect(mode).toHaveAttribute('title', 'Mode · Build');
  await expect(mode).not.toHaveClass(/\baccent\b/);
  await pick(page, 'Mode', 'Plan');
  await expect(mode).toHaveAttribute('title', 'Mode · Plan');
  await expect(mode).toHaveClass(/\baccent\b/);
  await page.screenshot({ path: 'artifacts/composer-phone-icons.png' });
  // A wider window names them again.
  await page.setViewportSize({ width: 900, height: 844 });
  await expect(mode).not.toHaveClass(/\baccent\b/);
  for (const [name, value] of [
    ['Mode', 'Plan'],
    ['Model', 'Opus 5.5'],
    ['Reasoning', 'Default'],
  ]) {
    await expect(picker(page, name)).toHaveText(value);
    expect(await whole(page, name)).toBe(true);
  }
});

test('the composer’s lists open inside the screen, and a long name gives way to the others @webkit', async ({
  page,
}) => {
  await open(page, 'Fable 5.2 with a preview name longer than any phone');
  await page.setViewportSize({ width: 360, height: 844 });
  // The popovers open above, inside the screen.
  const panel = page.locator('.picker-popover:popover-open');
  for (const name of ['Model', 'Reasoning']) {
    await picker(page, name).click();
    const box = (await panel.boundingBox())!;
    expect(box.x).toBeGreaterThanOrEqual(8);
    expect(box.x + box.width).toBeLessThanOrEqual(352);
    expect(box.y + box.height).toBeLessThanOrEqual((await picker(page, name).boundingBox())!.y);
    await page.keyboard.press('Escape');
    await expect(panel).toHaveCount(0);
  }
  await pick(page, 'Model', 'Fable 5.2 with a preview name longer than any phone');
  for (const width of [700, 1380]) {
    await page.setViewportSize({ width, height: 844 });
    await besideSend(page);
    expect([await whole(page, 'Model'), await whole(page, 'Reasoning')]).toEqual([false, true]);
  }
});
