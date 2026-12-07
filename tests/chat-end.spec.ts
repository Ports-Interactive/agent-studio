import { test, expect, type Locator, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';

// A chat scrolled all the way down follows its end, and comes back there. These tests draw at 150%
// as Windows scales a display, where the browser scrolls by fractions of a pixel, and turn the
// wheel through the browser's own smooth scrolling: Playwright's device scale keeps whole pixels
// and its wheel jumps.
test.use({
  viewport: null,
  launchOptions: {
    args: [
      '--force-device-scale-factor=1.5',
      '--window-size=1380,900',
      '--enable-gpu-benchmarking',
    ],
    ignoreDefaultArgs: ['--hide-scrollbars'],
  },
});

const scroller = (page: Page) => page.locator('.chat-scroll');
const fromEnd = (scroll: Locator) =>
  scroll.evaluate((el) => el.scrollHeight - el.clientHeight - el.scrollTop);
const paragraphs = (label: string, count: number) =>
  Array.from({ length: count }, (_, i) => `${label} paragraph ${i + 1}.`).join('\n\n');
const paragraph = (page: Page, text: string) => page.getByText(text, { exact: true });
const frames = (page: Page) =>
  page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
  );

async function open(page: Page) {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  expect(await page.evaluate(() => devicePixelRatio)).toBe(1.5);
}
const runs = (page: Page) => page.evaluate(() => Object.keys((window as any).capabilityRuns ?? {}));
// Sends the first message of a new chat, whose reply runs on.
async function begin(page: Page, title: string) {
  const known = await runs(page);
  await page.getByLabel('Message', { exact: true }).fill(title);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect.poll(async () => (await runs(page)).length).toBe(known.length + 1);
  return (await runs(page)).find((run) => !known.includes(run))!;
}
const newChat = (page: Page) =>
  page.getByRole('button', { name: 'New conversation', exact: true }).first().click();
const choose = (page: Page, title: string) =>
  page.locator('.conversation-item', { hasText: title }).click();
// Reports an event of a running reply. A text event carries the whole answer so far.
const emit = (page: Page, run: string, event: unknown) =>
  page.evaluate(({ run, event }) => (window as any).capabilityRuns[run].emit(event), {
    run,
    event,
  });
const write = (page: Page, run: string, text: string) => emit(page, run, { kind: 'text', text });
// Reports an event a moment after the reader's next turn of the wheel, key or press, while the
// browser still carries the chat to where its end was.
const meanwhile = (page: Page, input: string, run: string, event: unknown) =>
  page.evaluate(
    ({ input, run, event }) => {
      addEventListener(
        input,
        () => setTimeout(() => (window as any).capabilityRuns[run].emit(event), 60),
        { once: true, capture: true, passive: true },
      );
    },
    { input, run, event },
  );
// Turns the wheel over the middle of something that scrolls, about as fast as a hand does, and
// waits until the browser has carried it all the way.
const turnWheel = (scroll: Locator, notches: number) =>
  scroll.evaluate(async (el, notches) => {
    const wheel = (window as any).chrome.gpuBenchmarking;
    const box = el.getBoundingClientRect();
    const [x, y] = [box.left + box.width / 2, box.top + box.height / 2];
    const direction = notches < 0 ? 'up' : 'down';
    for (let i = 0; i < Math.abs(notches); i++) {
      const pause = new Promise((done) => setTimeout(done, 70));
      await new Promise<void>((done) =>
        wheel.smoothScrollBy(100, done, x, y, wheel.MOUSE_INPUT, direction, 400_000, false),
      );
      await pause;
    }
    let top = el.scrollTop;
    for (let still = 0; still < 10; still = el.scrollTop === top ? still + 1 : 0) {
      top = el.scrollTop;
      await new Promise(requestAnimationFrame);
    }
  }, notches);
// The last pixels of a smooth scroll as a fast display draws them, in steps shorter than a pixel.
const lastSteps = (scroll: Locator) =>
  scroll.evaluate(async (el) => {
    const frame = () => new Promise((done) => requestAnimationFrame(done));
    const left = () => el.scrollHeight - el.clientHeight - el.scrollTop;
    el.scrollTop += left() - 8;
    await frame();
    while (left() >= 2 / 3) {
      await frame();
      el.scrollTop += 2 / 3;
    }
    await frame();
  });

for (const [name, scrollDown] of [
  ['with the wheel', (scroll: Locator) => turnWheel(scroll, 7)],
  ['in steps shorter than a pixel', lastSteps],
] as const)
  test(`a running chat scrolled all the way down ${name} comes back at its end and follows it`, async ({
    page,
  }) => {
    await open(page);
    const first = await begin(page, 'First task');
    await write(page, first, paragraphs('First', 90));
    await expect(paragraph(page, 'First paragraph 90.')).toBeInViewport();
    await turnWheel(scroller(page), -4);
    await expect.poll(() => fromEnd(scroller(page))).toBeGreaterThan(300);
    await scrollDown(scroller(page));
    await expect.poll(() => fromEnd(scroller(page))).toBeLessThan(1);

    // Read last a few pixels above the end it had come to, the chat used to come back there.
    await newChat(page);
    const second = await begin(page, 'Second task');
    await write(page, second, paragraphs('Second', 90));
    await write(page, first, paragraphs('First', 120));
    await choose(page, 'First task');
    await expect(paragraph(page, 'First paragraph 120.')).toBeInViewport();
    await expect.poll(() => fromEnd(scroller(page))).toBeLessThan(1);
    await write(page, first, paragraphs('First', 130));
    await expect(paragraph(page, 'First paragraph 130.')).toBeInViewport();

    // It follows the end it was scrolled to without leaving it, too.
    await turnWheel(scroller(page), -4);
    await expect.poll(() => fromEnd(scroller(page))).toBeGreaterThan(300);
    await scrollDown(scroller(page));
    await expect.poll(() => fromEnd(scroller(page))).toBeLessThan(1);
    await write(page, first, paragraphs('First', 140));
    await expect(paragraph(page, 'First paragraph 140.')).toBeInViewport();
  });

for (const [name, input, scrollDown] of [
  ['the wheel', 'wheel', (page: Page) => turnWheel(scroller(page), 3)],
  ['the End key', 'keydown', (page: Page) => page.keyboard.press('End')],
  ['the Page Down key', 'keydown', (page: Page) => page.keyboard.press('PageDown')],
  ['the space bar', 'keydown', (page: Page) => page.keyboard.press('Space')],
  [
    'the scrollbar',
    'pointerdown',
    async (page: Page) => {
      // Its track, below the thumb.
      const box = (await scroller(page).boundingBox())!;
      await page.mouse.click(box.x + box.width - 5, box.y + box.height - 24);
    },
  ],
] as const)
  test(`a chat that writes on while ${name} takes the reader to its end follows it`, async ({
    page,
  }) => {
    await open(page);
    const run = await begin(page, 'First task');
    await write(page, run, paragraphs('First', 90));
    await expect(paragraph(page, 'First paragraph 90.')).toBeInViewport();
    // A click beside the text leaves focus nowhere, and keys scroll the chat.
    const box = (await scroller(page).boundingBox())!;
    await page.mouse.click(box.x + box.width - 40, box.y + 120);
    await turnWheel(scroller(page), -1);
    await expect.poll(() => fromEnd(scroller(page))).toBeGreaterThan(95);
    await meanwhile(page, input, run, { kind: 'text', text: paragraphs('First', 93) });
    await scrollDown(page);
    // The browser stops where the end was, three paragraphs short.
    await expect(paragraph(page, 'First paragraph 93.')).toBeInViewport();
    await expect.poll(() => fromEnd(scroller(page))).toBeLessThan(1);
    await newChat(page);
    await write(page, run, paragraphs('First', 120));
    await choose(page, 'First task');
    await expect(paragraph(page, 'First paragraph 120.')).toBeInViewport();
    await expect.poll(() => fromEnd(scroller(page))).toBeLessThan(1);
  });

// An artifact that opens by itself beside the chat, whose text then takes more lines.
const artifact = {
  kind: 'artifact',
  artifact: { id: 'map', revision: 1, title: 'Map', language: 'html', source: '<h1>Map</h1>' },
};
const passages = (count: number) =>
  Array.from(
    { length: count },
    (_, i) => `Passage ${i + 1}. ${'And so it goes on. '.repeat(50)}`,
  ).join('\n\n');

test('a chat an artifact opens beside while the wheel takes the reader to its end follows it', async ({
  page,
}) => {
  await open(page);
  const run = await begin(page, 'First task');
  await write(page, run, passages(20));
  await expect(page.getByText('Passage 20.')).toBeInViewport();
  const range = () => scroller(page).evaluate((el) => el.scrollHeight - el.clientHeight);
  const before = await range();
  await turnWheel(scroller(page), -1);
  await expect.poll(() => fromEnd(scroller(page))).toBeGreaterThan(95);
  await meanwhile(page, 'wheel', run, artifact);
  await turnWheel(scroller(page), 1);
  await expect(page.locator('#artifact-viewer')).toHaveClass(/docked/);
  await expect.poll(range).toBeGreaterThan(before + 300);
  await expect.poll(() => fromEnd(scroller(page))).toBeLessThan(2);
  await write(page, run, passages(25));
  await expect(page.getByText('Passage 25.')).toBeInViewport();
});

test('a reader who scrolls on as an artifact opens beside the chat goes on from the same line', async ({
  page,
}) => {
  await open(page);
  const run = await begin(page, 'First task');
  await write(page, run, passages(20));
  await expect(page.getByText('Passage 20.')).toBeInViewport();
  // How far below the top of the view the passage being read begins.
  const passage = page.getByText('Passage 15.');
  const offset = () =>
    passage.evaluate(
      (p) => p.getBoundingClientRect().top - p.closest('.chat-scroll')!.getBoundingClientRect().top,
    );
  const range = () => scroller(page).evaluate((el) => el.scrollHeight - el.clientHeight);
  const before = await range();
  await turnWheel(scroller(page), -1);
  const above = await offset();
  await scroller(page).evaluate((el, by) => el.scrollBy(0, by), above + 10);
  await frames(page);
  const start = await offset();
  await meanwhile(page, 'wheel', run, artifact);
  await turnWheel(scroller(page), 1);
  await expect(page.locator('#artifact-viewer')).toHaveClass(/docked/);
  // In the longer chat they are past where its end was, which they had not been going to.
  await expect.poll(range).toBeGreaterThan(before + 300);
  expect(await scroller(page).evaluate((el) => el.scrollTop)).toBeGreaterThan(before);
  expect(Math.abs((await offset()) - (start - 100))).toBeLessThan(2);
  expect(await fromEnd(scroller(page))).toBeGreaterThan(300);
});

test('a reader who goes on into a long passage that arrived stays in it', async ({ page }) => {
  await open(page);
  const run = await begin(page, 'First task');
  await write(page, run, paragraphs('First', 90));
  await expect(paragraph(page, 'First paragraph 90.')).toBeInViewport();
  await turnWheel(scroller(page), -2);
  await expect.poll(() => fromEnd(scroller(page))).toBeGreaterThan(150);
  await write(page, run, paragraphs('First', 200));
  await expect.poll(() => fromEnd(scroller(page))).toBeGreaterThan(3000);
  // Long enough to see it, then past where the chat ended before.
  await page.waitForTimeout(400);
  const before = await fromEnd(scroller(page));
  await turnWheel(scroller(page), 3);
  await expect.poll(() => fromEnd(scroller(page))).toBeLessThan(before - 250);
  await page.waitForTimeout(300);
  expect(await fromEnd(scroller(page))).toBeGreaterThan(before - 350);
});

test('a reader who opens a call at the end and goes on into it stays in it', async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    const stdout = Array.from({ length: 60 }, (_, i) => `module ${i + 1} built\n`).join('');
    (window as any).toolOutputs = { 'claude:build': { stdout, exitCode: 0 } };
  });
  const run = await begin(page, `First task\n${paragraphs('Context', 30)}`);
  await emit(page, run, {
    kind: 'tool',
    tool: {
      id: 'claude:build',
      name: 'Run command',
      category: 'tool',
      operation: 'command',
      commandRun: true,
      command: 'npm run build',
      revision: 1,
      status: 'complete',
      sources: [],
      agents: [],
      output: { lines: 60, bytes: 1000, exitCode: 0 },
    },
  });
  const call = page.locator('.live-row > summary');
  await expect(call).toBeInViewport();
  await expect.poll(() => fromEnd(scroller(page))).toBeLessThan(1);
  // What opened lies below the end as it was a moment before, which the wheel then passes.
  await call.click();
  await turnWheel(scroller(page), 1);
  await expect(page.getByRole('region', { name: 'Output text' })).toContainText('module 60 built');
  await page.waitForTimeout(300);
  expect(await fromEnd(scroller(page))).toBeGreaterThan(150);
  await expect(call).toBeInViewport();
});

test('the first steps up from the end leave it', async ({ page }) => {
  await open(page);
  const run = await begin(page, 'First task');
  await write(page, run, paragraphs('First', 90));
  await expect(paragraph(page, 'First paragraph 90.')).toBeInViewport();
  await expect.poll(() => fromEnd(scroller(page))).toBeLessThan(1);
  // The wheel's smooth scroll begins with steps of a pixel or less.
  const top = await scroller(page).evaluate(async (scroll) => {
    scroll.dispatchEvent(new WheelEvent('wheel', { deltaY: -100, bubbles: true }));
    scroll.scrollTop -= 4 / 3;
    await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
    return scroll.scrollTop;
  });
  await write(page, run, paragraphs('First', 93));
  await expect(paragraph(page, 'First paragraph 93.')).toBeAttached();
  await frames(page);
  expect(await scroller(page).evaluate((scroll) => scroll.scrollTop)).toBe(top);
});

test('a wheel turned up in a chat that fits its view leaves it following', async ({ page }) => {
  await open(page);
  const run = await begin(page, 'First task');
  await write(page, run, paragraphs('First', 3));
  await expect(paragraph(page, 'First paragraph 3.')).toBeInViewport();
  await turnWheel(scroller(page), -2);
  await write(page, run, paragraphs('First', 60));
  await expect(paragraph(page, 'First paragraph 60.')).toBeInViewport();
  await expect.poll(() => fromEnd(scroller(page))).toBeLessThan(1);
});

test("a running sub-agent's conversation scrolled to its end follows it and comes back there", async ({
  page,
}) => {
  await open(page);
  const run = await begin(page, 'First task');
  let revision = 0;
  const said = (count: number) => ({
    kind: 'tool',
    tool: {
      id: 'claude:agents',
      name: 'Sub-agents',
      category: 'agent',
      revision: ++revision,
      status: 'running',
      sources: [],
      agents: [
        {
          id: 'reader',
          name: 'Explore the auth flow',
          status: 'running',
          task: 'Find where sessions are created.',
          messages: [{ id: 'm1', text: paragraphs('Finding', count), complete: false, after: 0 }],
        },
      ],
    },
  });
  await emit(page, run, said(60));
  await page.locator('.reply-footer .progress-toggle', { hasText: 'Sub-agents' }).click();
  await page.getByRole('region', { name: 'Sub-agents' }).getByRole('button').first().click();
  const panel = page.getByRole('dialog', { name: 'Explore the auth flow' });
  const scroll = panel.locator('.panel-scroll');
  const finding = (n: number) => panel.getByText(`Finding paragraph ${n}.`, { exact: true });
  await expect(finding(60)).toBeInViewport();
  await turnWheel(scroll, -2);
  await expect.poll(() => fromEnd(scroll)).toBeGreaterThan(150);
  await turnWheel(scroll, 1);
  await meanwhile(page, 'wheel', run, said(63));
  await turnWheel(scroll, 1);
  await expect(finding(63)).toBeInViewport();
  await expect.poll(() => fromEnd(scroll)).toBeLessThan(1);

  await newChat(page);
  await expect(panel).toHaveCount(0);
  await emit(page, run, said(90));
  await choose(page, 'First task');
  await expect(finding(90)).toBeInViewport();
  await expect.poll(() => fromEnd(scroll)).toBeLessThan(1);
});
