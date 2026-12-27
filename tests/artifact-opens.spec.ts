import { test, expect, type Locator, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { lastPageRequest, openedPages, recordPages } from './claude-pages-helper';

// An artifact opens by itself as its chat's reply makes it, changes it or makes another (requested
// 2026-12-06, `src/lib/side-panels.ts`): beside its own chat, on screen or not, without taking
// focus, and again once the reader closed it (reported 2026-12-27).

const input = (page: Page) => page.getByLabel('Message', { exact: true });
const row = (page: Page, title: string) => page.locator('.conversation-item', { hasText: title });
const newChat = (page: Page) =>
  page.getByRole('button', { name: 'New conversation', exact: true }).first().click();
// Opens a chat from its sidebar row with the keyboard, which leaves focus on the row in every
// engine: WebKit does not focus a button it clicks.
async function choose(page: Page, title: string) {
  await row(page, title).focus();
  await page.keyboard.press('Enter');
  await expect(row(page, title)).toHaveAttribute('aria-current', 'page');
}

/** Sends a message in the open chat, whose reply the mock CLI holds until the test ends it. */
async function ask(page: Page, text: string): Promise<string> {
  const runs = () => page.evaluate(() => Object.keys((window as any).capabilityRuns ?? {}));
  const before = await runs();
  await input(page).fill(text);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect.poll(async () => (await runs()).length).toBe(before.length + 1);
  return (await runs()).find((run) => !before.includes(run))!;
}
const emit = (page: Page, runId: string, ...events: unknown[]) =>
  page.evaluate(
    ({ runId, events }) => {
      for (const event of events) (window as any).capabilityRuns[runId].emit(event);
    },
    { runId, events },
  );
async function finish(page: Page, runId: string, text: string, status = 'complete') {
  await emit(page, runId, { kind: 'text', text });
  await page.evaluate(({ runId, status }) => (window as any).capabilityRuns[runId].finish(status), {
    runId,
    status,
  });
}

type Published = { id: string; url: string; title: string };
const claudePage = (digit: number, title: string): Published => {
  const id = `00000000-0000-4000-8000-00000000000${digit}`;
  return { id, url: `https://claude.ai/code/artifact/${id}`, title };
};
const report = claudePage(1, 'Quarterly report');
const notes = claudePage(2, 'Release notes');
/** A claude.ai artifact as the host reports it each time the reply publishes it. */
const publish = (artifact: Published, revision: number, extra = {}) => ({
  kind: 'publishedartifact',
  publishedArtifact: { ...artifact, revision },
  open: true,
  ...extra,
});
/** A page the reply shows with its show_artifact tool: a button that counts its clicks. */
const show = (id: string, revision: number, title: string) => ({
  kind: 'artifact',
  artifact: { id, revision, title, language: 'html', source: counter(`${title} ${revision}`) },
});
const counter = (heading: string) =>
  `<!doctype html><title>${heading}</title><h1>${heading}</h1><button onclick="this.textContent=Number(this.textContent)+1">0</button>`;

/** The claude.ai artifact on screen. */
const claudeViewer = (page: Page) => page.locator('#claude-page-viewer');
/** The page of a reply on screen. */
const viewer = (page: Page) => page.locator('#artifact-viewer');
const preview = (page: Page) => page.frameLocator('#artifact-viewer iframe');
const named = (panel: Locator, title: string) =>
  panel.getByRole('heading', { name: title, exact: true });
const panels = (page: Page) => page.locator('#artifact-viewer, #claude-page-viewer');
const modal = (panel: Locator) => panel.evaluate((element) => element.matches(':modal'));
async function close(panel: Locator) {
  await panel.getByRole('button', { name: 'Close artifact', exact: true }).click();
}

async function open(page: Page, platform?: string) {
  await mockDesktop(page, 'capabilities');
  await recordPages(page, platform);
  await page.goto('/');
  await chooseTestFolder(page);
}

test('an artifact opens beside the chat as the reply makes it, changes it or makes another @webkit', async ({
  page,
}) => {
  await open(page);
  const run = await ask(page, 'Publish the quarterly report');
  // The reader is already writing the next message.
  await input(page).fill('Then compare it');
  await emit(page, run, publish(report, 1));
  const panel = claudeViewer(page);
  await expect(panel).toHaveClass(/docked/);
  await expect(named(panel, 'Quarterly report')).toBeVisible();
  await expect(input(page)).toBeFocused();
  await page.keyboard.type(' with last year');
  await expect(input(page)).toHaveValue('Then compare it with last year');
  await expect.poll(async () => (await lastPageRequest(page))?.bounds ?? null).not.toBeNull();
  const first = await lastPageRequest(page);
  expect(first.url).toBe(report.url);

  // Changed, it loads again where it is.
  await emit(page, run, publish({ ...report, title: 'Quarterly report, checked' }, 2));
  await expect(named(panel, 'Quarterly report, checked')).toBeVisible();
  await expect.poll(async () => (await lastPageRequest(page)).load).not.toBe(first.load);
  expect((await lastPageRequest(page)).url).toBe(report.url);

  // Another takes its place, and a picker the reader has open stays open.
  await page.getByRole('combobox', { name: 'Model', exact: true }).click();
  const models = page.getByRole('option');
  await expect(models.first()).toBeVisible();
  const focus = () => page.evaluate(() => document.activeElement?.outerHTML);
  const focused = await focus();
  await emit(page, run, publish(notes, 1));
  await expect(named(panel, 'Release notes')).toBeVisible();
  await expect(panel).toHaveCount(1);
  await expect(panel).toHaveClass(/docked/);
  await expect(models.first()).toBeVisible();
  expect(await focus()).toBe(focused);
  await page.keyboard.press('Escape');
  await expect(models).toHaveCount(0);
  await expect.poll(async () => (await lastPageRequest(page)).url).toBe(notes.url);

  // A page of the reply's own follows the same rule, and the reply's end leaves it there.
  await emit(page, run, show('counter', 1, 'Counter'));
  await expect(named(viewer(page), 'Counter')).toBeVisible();
  await expect(viewer(page)).toHaveClass(/docked/);
  await expect(panel).toHaveCount(0);
  await finish(page, run, 'Both are published, and the counter works.');
  await expect(page.getByRole('button', { name: 'Send message', exact: true })).toBeVisible();
  await expect(preview(page).getByRole('heading')).toHaveText('Counter 1');
  await expect(input(page)).toHaveValue('Then compare it with last year');
  // Nothing went to the browser.
  expect(await openedPages(page)).toEqual([]);
  await page.screenshot({ path: 'artifacts/artifact-opens.png' });
});

/** The reply starts a sub-agent, whose row in its footer opens it in the side panel. */
const starts = (name: string) => ({
  kind: 'tool',
  tool: {
    id: 'claude:agents',
    name: 'Sub-agents',
    category: 'agent',
    revision: 1,
    status: 'running',
    sources: [],
    agents: [{ id: 'helper', name, status: 'running' }],
  },
});
/** Something of the reply to wait for, after what opens nothing. */
const says = (text: string) => ({ kind: 'progress', id: text, revision: 1, text });

test('an artifact the reader closed opens again as the reply changes it or makes another @webkit', async ({
  page,
}) => {
  await open(page);
  const run = await ask(page, 'Publish the quarterly report');
  const panel = claudeViewer(page);
  const version = (n: number) => ({ ...report, title: `Report ${n}` });
  await emit(page, run, publish(version(1), 1));
  await expect(named(panel, 'Report 1')).toBeVisible();
  await expect.poll(async () => (await lastPageRequest(page))?.bounds ?? null).not.toBeNull();
  const first = await lastPageRequest(page);
  await close(panel);
  await expect(panel).toHaveCount(0);
  // The same version again is no news.
  await emit(page, run, publish(version(1), 1), says('Still at it.'));
  await expect(page.getByText('Still at it.')).toBeVisible();
  await expect(panel).toHaveCount(0);

  // Changed, it is there again as it is now, beside whoever is writing.
  await input(page).fill('Then');
  await emit(page, run, publish(version(2), 2));
  await expect(named(panel, 'Report 2')).toBeVisible();
  await expect(panel).toHaveClass(/docked/);
  await expect(input(page)).toBeFocused();
  await page.keyboard.type(' add the totals');
  await expect(input(page)).toHaveValue('Then add the totals');
  await expect.poll(async () => (await lastPageRequest(page)).bounds).not.toBeNull();
  expect((await lastPageRequest(page)).load).not.toBe(first.load);

  // Another opens too, on claude.ai or of the reply's own, and then the first one again.
  await close(panel);
  await emit(page, run, publish(notes, 1));
  await expect(named(panel, 'Release notes')).toBeVisible();
  await close(panel);
  await emit(page, run, show('counter', 1, 'Counter'));
  await expect(named(viewer(page), 'Counter')).toBeVisible();
  await close(viewer(page));
  await emit(page, run, show('counter', 2, 'Counter'));
  await expect(preview(page).getByRole('heading')).toHaveText('Counter 2');
  await close(viewer(page));
  await emit(page, run, publish(version(3), 3));
  await expect(named(panel, 'Report 3')).toBeVisible();

  // What a reply ends with stays closed, and the next one counts its revisions from one.
  await close(panel);
  await finish(page, run, 'Published it.');
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);
  await expect(panels(page)).toHaveCount(0);
  const next = await ask(page, 'Rename it');
  await expect(panels(page)).toHaveCount(0);
  await emit(page, next, publish(version(4), 1));
  await expect(named(panel, 'Report 4')).toBeVisible();
  await expect(panel).toHaveClass(/docked/);
});

test('what the reader opened in the place of an artifact stays until they close it or write again', async ({
  page,
}) => {
  await open(page);
  const run = await ask(page, 'Publish the quarterly report');
  const panel = claudeViewer(page);
  const card = page.getByRole('button', { name: 'Quarterly report claude.ai', exact: true });
  let revision = 0;
  const changes = async (run: string, first = false) => {
    revision = first ? 1 : revision + 1;
    await emit(page, run, publish(notes, revision), says(`Version ${revision} is out.`));
    await expect(page.getByText(`Version ${revision} is out.`).last()).toBeVisible();
  };
  await emit(page, run, publish(report, 1));
  await expect(named(panel, 'Quarterly report')).toBeVisible();
  await changes(run);
  await expect(named(panel, 'Release notes')).toBeVisible();
  /** The report opens in the place of the notes, whose next version leaves it there. */
  const replaces = async (run: string) => {
    await card.click();
    await expect(named(panel, 'Quarterly report')).toBeVisible();
    await changes(run);
    await expect(named(panel, 'Quarterly report')).toBeVisible();
  };
  await replaces(run);
  await close(panel);
  await expect(panel).toHaveCount(0);
  await changes(run);
  await expect(named(panel, 'Release notes')).toBeVisible();

  // A sub-agent they opened there does too.
  await emit(page, run, starts('Check the totals'));
  await page.locator('.reply-footer .progress-toggle', { hasText: 'Sub-agents' }).click();
  await page.getByRole('region', { name: 'Sub-agents' }).getByRole('button').first().click();
  const helper = page.locator('#subagent-panel');
  await expect(helper).toBeVisible();
  await changes(run);
  await expect(helper).toBeVisible();
  await expect(panel).toHaveCount(0);
  await helper.getByRole('button', { name: 'Close sub-agent' }).click();
  await expect(helper).toHaveCount(0);
  await changes(run);
  await expect(named(panel, 'Release notes')).toBeVisible();

  // One that gave way to another holds nothing back either.
  await replaces(run);
  await emit(page, run, show('counter', 1, 'Counter'));
  await expect(named(viewer(page), 'Counter')).toBeVisible();
  await changes(run);
  await expect(named(panel, 'Release notes')).toBeVisible();

  // The sub-agent stays as something else opens over the chat and closes again, until it closes too.
  await page.getByRole('region', { name: 'Sub-agents' }).getByRole('button').first().click();
  await expect(helper).toBeVisible();
  await page.getByRole('button', { name: 'Counter Open HTML', exact: true }).click();
  expect(await modal(viewer(page))).toBe(true);
  await close(viewer(page));
  await expect(viewer(page)).toHaveCount(0);
  await changes(run);
  await expect(helper).toBeVisible();
  await expect(panel).toHaveCount(0);
  await helper.getByRole('button', { name: 'Close sub-agent' }).click();
  await changes(run);
  await expect(named(panel, 'Release notes')).toBeVisible();

  // A steer asks for what comes next.
  await replaces(run);
  await input(page).fill('Add the totals');
  await page.getByRole('button', { name: 'Steer', exact: true }).click();
  await expect(input(page)).toHaveValue('');
  await expect(named(panel, 'Quarterly report')).toBeVisible();
  await changes(run);
  await expect(named(panel, 'Release notes')).toBeVisible();

  // So does an answer.
  await replaces(run);
  await page.evaluate((runId) => {
    const w = window as any;
    w.testQuestion = {
      id: crypto.randomUUID(),
      revision: 1,
      status: 'pending',
      questions: [
        {
          id: 'color',
          header: 'Color',
          question: 'Choose a color',
          multiSelect: false,
          options: [{ label: 'Blue', description: 'Blue color' }],
        },
      ],
    };
    w.capabilityRuns[runId].emit({ kind: 'question', question: w.testQuestion });
  }, run);
  const form = page.getByRole('region', { name: 'Agent questions' });
  await form.getByRole('radio', { name: 'Blue' }).check();
  await form.getByRole('button', { name: /^Send answer/ }).click();
  await expect(form).toHaveCount(0);
  await changes(run);
  await expect(named(panel, 'Release notes')).toBeVisible();

  // And the next message, whose reply counts its revisions from one.
  await replaces(run);
  await finish(page, run, 'Published both.');
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);
  const next = await ask(page, 'Rename the notes');
  await expect(named(panel, 'Quarterly report')).toBeVisible();
  await changes(next, true);
  await expect(named(panel, 'Release notes')).toBeVisible();
});

test('an artifact opens beside its own chat while the reader is elsewhere @webkit', async ({
  page,
}) => {
  await open(page);
  const run = await ask(page, 'Build the counter');
  await newChat(page);
  await input(page).fill('Another task');
  await emit(page, run, show('counter', 1, 'Counter'));
  // Its sidebar row is there to wait for: the chat on screen gets no panel.
  await expect(row(page, 'Build the counter')).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.locator('.chat-workspace')).not.toHaveClass(/has-side-panel/);
  await expect(input(page)).toBeFocused();

  await choose(page, 'Build the counter');
  await expect(viewer(page)).toHaveClass(/docked/);
  await expect(preview(page).getByRole('heading')).toHaveText('Counter 1');
  await expect(row(page, 'Build the counter')).toBeFocused();
  // Settings hides it, and what the reply makes meanwhile shows in its place.
  const settings = page.getByRole('button', { name: 'Settings', exact: true });
  await settings.click();
  await expect(panels(page)).toHaveCount(0);
  await emit(page, run, show('counter', 2, 'Counter'), show('clock', 1, 'Clock'));
  await settings.click();
  await expect(named(viewer(page), 'Clock')).toBeVisible();
  await expect(viewer(page)).toHaveClass(/docked/);

  // The reader works in another app: it is there when they look back.
  await page.evaluate(() => Object.defineProperty(document, 'hasFocus', { value: () => false }));
  await emit(page, run, show('counter', 3, 'Counter'));
  await expect(preview(page).getByRole('heading')).toHaveText('Counter 3');
  await finish(page, run, 'Both work.');
});

// Going from a chat with a claude.ai artifact beside it to another left the window following the first
// chat's panel: the other's cards opened nothing, Close left its artifact there, and the chat opened
// after that showed its running reply's comments and reasoning blank (2026-12-22).
test('going between chats with claude.ai artifacts keeps the panel and the texts of each', async ({
  page,
}) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await open(page);
  const texts = page.locator('.progress-message, .reasoning-text');
  const panel = claudeViewer(page);
  const chats = [
    { title: 'Publish the quarterly report', artifact: report, says: 'The figures come first.' },
    { title: 'Write the release notes', artifact: notes, says: 'Every change gets a line.' },
    { title: 'Watch the build', says: 'It builds the **window** now.' },
  ];
  for (const { title, artifact, says } of chats) {
    await newChat(page);
    const run = await ask(page, title);
    await emit(
      page,
      run,
      { kind: 'progress', id: `comment-${title}`, revision: 1, text: says },
      { kind: 'reasoning', id: 'thought:0', revision: 1, text: 'One by one.', truncated: false },
      ...(artifact ? [publish(artifact, 1)] : []),
    );
    if (artifact) await expect(named(panel, artifact.title)).toBeVisible();
  }
  const shows = async (title: string, says: string, artifact?: Published) => {
    await choose(page, title);
    await expect(texts).toHaveText([says, 'One by one.']);
    if (artifact) await expect(named(panel, artifact.title)).toBeVisible();
    else await expect(panel).toHaveCount(0);
  };
  const [first, second, third] = chats;
  const card = (title: string) =>
    page.getByRole('button', { name: `${title} claude.ai`, exact: true }).click();

  // From one with its artifact beside it to another with its own, which closes and opens again.
  await shows(first.title, first.says, report);
  await shows(second.title, second.says, notes);
  await close(panel);
  await expect(panel).toHaveCount(0);
  await card(notes.title);
  await expect(named(panel, notes.title)).toBeVisible();
  await close(panel);
  await expect(panel).toHaveCount(0);
  // To one that closed its own, whose card opens it.
  await shows(first.title, first.says, report);
  await shows(second.title, second.says);
  await card(notes.title);
  await expect(named(panel, notes.title)).toBeVisible();
  // One closed before its reader goes on to a chat without any.
  await shows(first.title, first.says, report);
  await close(panel);
  await shows(third.title, 'It builds the window now.');
  expect(errors).toEqual([]);
  // Each pane heard that its own artifact went.
  const ends = await page.evaluate(() =>
    (window as any).pageRequests
      .filter((request: any) => !request.bounds && ['gone', 'closed'].includes(request.why))
      .map((request: any) => `${request.url.slice(-1)} ${request.why}`),
  );
  expect(ends.slice(-6)).toEqual(['1 gone', '2 closed', '2 closed', '1 gone', '2 gone', '1 closed']);
});

test('an artifact the reader reads in the modal stays, and the next waits behind it', async ({
  page,
}) => {
  await open(page);
  const run = await ask(page, 'Build the counter and the clock');
  await emit(page, run, show('counter', 1, 'Counter'));
  await viewer(page).getByRole('button', { name: 'Open in modal', exact: true }).click();
  expect(await modal(viewer(page))).toBe(true);
  await preview(page).getByRole('button').click();
  await emit(page, run, show('clock', 1, 'Clock'), publish(report, 1));
  await expect(page.locator('.published-card')).toHaveCount(1);
  await expect(named(viewer(page), 'Counter')).toBeVisible();
  expect(await modal(viewer(page))).toBe(true);
  await expect(preview(page).getByRole('button')).toHaveText('1');
  // Closing it shows the latest beside the chat.
  await close(viewer(page));
  await expect(viewer(page)).toHaveCount(0);
  await expect(named(claudeViewer(page), 'Quarterly report')).toBeVisible();
  await expect(claudeViewer(page)).toHaveClass(/docked/);
  await close(claudeViewer(page));
  await expect(panels(page)).toHaveCount(0);
  await finish(page, run, 'All three are ready.');
});

test('a window without room beside the chat opens an artifact over it only for a reader who follows the reply', async ({
  page,
}) => {
  await page.setViewportSize({ width: 1000, height: 800 });
  await open(page);
  const run = await ask(page, 'Build the counter');
  const card = (title: string) =>
    page.getByRole('button', { name: `${title} Open HTML`, exact: true });
  // The reader writes: it waits as a card.
  await input(page).fill('Then');
  await emit(page, run, show('counter', 1, 'Counter'));
  await expect(card('Counter')).toBeVisible();
  await expect(panels(page)).toHaveCount(0);
  await expect(input(page)).toBeFocused();

  // With nothing else at hand, it opens over the chat, as its card opens it.
  await input(page).fill('');
  await emit(page, run, show('counter', 2, 'Counter'));
  await expect(preview(page).getByRole('heading')).toHaveText('Counter 2');
  expect(await modal(viewer(page))).toBe(true);
  // What comes next waits behind what they read.
  await emit(page, run, show('clock', 1, 'Clock'));
  await expect(card('Clock')).toHaveCount(1);
  await expect(named(viewer(page), 'Counter')).toBeVisible();
  await close(viewer(page));
  await expect(named(viewer(page), 'Clock')).toBeVisible();
  await close(viewer(page));
  await expect(panels(page)).toHaveCount(0);

  // Above the end of the chat, they read something else.
  const long = Array.from({ length: 60 }, (_, i) => `Step ${i + 1} of the notes.`).join('\n\n');
  await emit(page, run, { kind: 'progress', id: 'notes', revision: 1, text: long });
  await page.locator('.chat-scroll').hover();
  await page.mouse.wheel(0, -900);
  await expect(page.getByRole('button', { name: 'Jump to latest', exact: true })).toBeVisible();
  await emit(page, run, show('map', 1, 'Map'));
  await expect(card('Map')).toHaveCount(1);
  await expect(panels(page)).toHaveCount(0);

  // With room, it stands beside the chat, and goes while there is none.
  await page.setViewportSize({ width: 1380, height: 900 });
  await expect(named(viewer(page), 'Map')).toBeVisible();
  await expect(viewer(page)).toHaveClass(/docked/);
  await page.setViewportSize({ width: 1000, height: 800 });
  await expect(panels(page)).toHaveCount(0);
  await expect(page.locator('.chat-workspace')).not.toHaveClass(/has-side-panel/);
  await page.setViewportSize({ width: 1380, height: 900 });
  await expect(viewer(page)).toHaveClass(/docked/);
  // One the reader opened stays with them, as a drawer.
  await viewer(page).getByRole('button', { name: 'Open in modal', exact: true }).click();
  await viewer(page).getByRole('button', { name: 'Open in side panel', exact: true }).click();
  await page.setViewportSize({ width: 1000, height: 800 });
  await expect(named(viewer(page), 'Map')).toBeVisible();
  expect(await modal(viewer(page))).toBe(true);
  await finish(page, run, 'All three work.');
});

test('a page written in the answer opens once its reply completes, and its card keeps it as it is', async ({
  page,
}) => {
  await open(page);
  const written = (title: string) =>
    `Here it is.\n\n\`\`\`html ${title}\n${counter(title)}\n\`\`\`\n\nClick it to count.`;
  const run = await ask(page, 'Write a counter');
  await emit(page, run, { kind: 'text', text: written('Counter') });
  const card = page.getByRole('button', { name: 'Counter Open HTML', exact: true });
  await expect(card).toBeVisible();
  await expect(panels(page)).toHaveCount(0);
  await finish(page, run, written('Counter'));
  await expect(viewer(page)).toHaveClass(/docked/);
  await preview(page).getByRole('button').click();
  await expect(preview(page).getByRole('button')).toHaveText('1');
  // Its card shows what the reader has, without starting it again.
  await card.click();
  expect(await modal(viewer(page))).toBe(true);
  await expect(preview(page).getByRole('button')).toHaveText('1');
  await close(viewer(page));
  await expect(panels(page)).toHaveCount(0);

  // A stopped reply delivered nothing, and html it only explains is code.
  const stopped = await ask(page, 'Write a clock');
  await finish(page, stopped, written('Clock'), 'cancelled');
  await expect(page.getByTestId('message').last()).toHaveAttribute('data-status', 'cancelled');
  await expect(page.getByRole('button', { name: 'Clock Open HTML', exact: true })).toBeVisible();
  await expect(panels(page)).toHaveCount(0);
  const explained = await ask(page, 'How do I center a div?');
  await finish(page, explained, 'Use flexbox:\n\n```html\n<div class="center">Hi</div>\n```');
  await expect(page.getByTestId('message').last()).toHaveAttribute('data-status', 'complete');
  await expect(page.getByTestId('message').last().locator('.code-block')).toBeVisible();
  await expect(panels(page)).toHaveCount(0);
});

test('an artifact that follows what is written to it stays loaded, until it is published again', async ({
  page,
}) => {
  await open(page);
  const run = await ask(page, 'Keep the tracker up to date');
  const panel = claudeViewer(page);
  const version = (n: number) => ({ ...report, title: `Tracker ${n}` });
  const loads = () =>
    page.evaluate(
      () =>
        [...new Set((window as any).pageRequests.map((request: { load: string }) => request.load))]
          .length,
    );
  // A write to a page no window shows yet opens it.
  await emit(page, run, publish(version(1), 1, { live: true }));
  await expect(named(panel, 'Tracker 1')).toBeVisible();
  await expect.poll(async () => (await lastPageRequest(page))?.bounds ?? null).not.toBeNull();
  expect(await loads()).toBe(1);
  await emit(page, run, publish(version(2), 2, { live: true }));
  await expect(named(panel, 'Tracker 2')).toBeVisible();
  expect(await loads()).toBe(1);
  await emit(page, run, publish(version(3), 3));
  await expect(named(panel, 'Tracker 3')).toBeVisible();
  await expect.poll(loads).toBe(2);
  // Left out of sight, it catches up with what it missed.
  await emit(page, run, publish(notes, 1));
  await expect(named(panel, 'Release notes')).toBeVisible();
  await emit(page, run, publish(version(4), 4, { live: true }));
  await expect(named(panel, 'Tracker 4')).toBeVisible();
  await expect.poll(loads).toBe(4);
  await finish(page, run, 'The tracker is up to date.');
});

// Reported 2026-12-27: "if I have the artifact opened and then the agent updates it, it keeps
// showing the older version (doesn't refresh)". An artifact is private to the account that published
// it, so an agent on another account has a chat it starts publish it, and several chats work on one.
test('an artifact another chat publishes loads again where it is open @webkit', async ({
  page,
}) => {
  await open(page);
  const panel = claudeViewer(page);
  const load = async () => (await lastPageRequest(page))?.load;
  const theirs = { ...report, title: 'Quarterly report, with figures' };
  // One chat has it beside it, and another works on the same one.
  await newChat(page);
  const helper = await ask(page, 'Put the figures into the report');
  await newChat(page);
  const run = await ask(page, 'Publish the quarterly report');
  await emit(page, run, publish(report, 1));
  await expect(named(panel, 'Quarterly report')).toBeVisible();
  await expect.poll(async () => (await lastPageRequest(page))?.bounds ?? null).not.toBeNull();
  await finish(page, run, 'It is published.');
  // The reader is writing the next message.
  await input(page).fill('Then compare it');
  let last = await load();
  const again = async () => {
    await expect.poll(load).not.toBe(last);
    last = await load();
    expect((await lastPageRequest(page)).url).toBe(report.url);
  };
  // Heard again, or written to a page that shows such writes by itself, it stays loaded.
  const stays = async () => {
    await expect.poll(async () => (await lastPageRequest(page))?.bounds ?? null).not.toBeNull();
    await page.waitForTimeout(300);
    expect(await load()).toBe(last);
  };
  await emit(page, helper, publish(theirs, 1));
  await again();
  await emit(page, helper, publish(theirs, 1));
  await stays();
  await emit(page, helper, publish(notes, 1));
  await stays();
  await emit(page, helper, publish(theirs, 2, { live: true }));
  await stays();
  // What it may use, declared after it was published, is a version of it too, which opens nothing.
  await emit(page, helper, publish(theirs, 3, { open: undefined }));
  await again();
  // It keeps the name its own chat's card has, and leaves the keyboard to who writes.
  await expect(named(panel, 'Quarterly report')).toBeVisible();
  await expect(panel).toHaveClass(/docked/);
  await expect(input(page)).toBeFocused();
  await expect(input(page)).toHaveValue('Then compare it');

  // Published while its reader is elsewhere, it loads again as they come back.
  await newChat(page);
  await expect(panel).toHaveCount(0);
  await emit(page, helper, publish(theirs, 4));
  await choose(page, 'Publish the quarterly report');
  await expect(named(panel, 'Quarterly report')).toBeVisible();
  await again();
  await finish(page, helper, 'The figures are in.');
});

test('a reloaded window opens only what its reply does from then on', async ({ page }) => {
  await open(page);
  const run = await ask(page, 'Publish the quarterly report');
  await emit(page, run, publish(report, 1));
  await expect(claudeViewer(page)).toHaveClass(/docked/);
  const saved = () =>
    page.evaluate(() => JSON.parse(localStorage.getItem('test-workspace') ?? 'null'));
  await expect
    .poll(async () => (await saved()).conversations[0].messages.at(-1).publishedArtifacts)
    .toHaveLength(1);
  // The app ran the reply on, and tells the new window all of it again.
  await page.evaluate(
    ({ runId, events }) => {
      const workspace = JSON.parse(localStorage.getItem('test-workspace')!);
      const session = workspace.appSessions.at(-1);
      localStorage.setItem(
        'test-app-session',
        JSON.stringify({
          id: session.id,
          startedAt: Date.parse(session.startedAt),
          reloaded: true,
        }),
      );
      localStorage.setItem(
        'test-live-runs',
        JSON.stringify([{ runId, conversationId: workspace.conversations[0].id, events }]),
      );
    },
    { runId: run, events: [{ kind: 'activity', text: 'Connected' }, publish(report, 1)] },
  );
  await page.reload();
  await row(page, 'Publish the quarterly report').click();
  await expect(
    page.getByRole('button', { name: 'Quarterly report claude.ai', exact: true }),
  ).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as any).followed)).toEqual([run]);
  await expect(panels(page)).toHaveCount(0);
  await page.evaluate(({ runId, event }) => (window as any).emitFollowed(runId, event), {
    runId: run,
    event: publish({ ...report, title: 'Annual report' }, 2),
  });
  await expect(named(claudeViewer(page), 'Annual report')).toBeVisible();
  await expect(claudeViewer(page)).toHaveClass(/docked/);
});

// A claude.ai pane whose WebView2 could not start held the window thread for 65 seconds, then
// left its empty window over the page for good, so the panel could no longer be closed
// (2026-12-08). The app now starts it aside and says why when it cannot (claude_pages.rs).
test('a claude.ai artifact that cannot start says why where its page would be, and Reload tries again', async ({
  page,
}) => {
  await open(page);
  const run = await ask(page, 'Publish the quarterly report');
  await emit(page, run, publish(report, 1));
  const panel = claudeViewer(page);
  await expect(named(panel, 'Quarterly report')).toBeVisible();
  await expect.poll(async () => (await lastPageRequest(page))?.bounds ?? null).not.toBeNull();
  const shown = await lastPageRequest(page);
  const fail = (account: string, error: string) =>
    page.evaluate(
      ({ account, error }) =>
        (window as any).emitTauriEvent('studio-claude-page-failed', { account, error }),
      { account, error },
    );
  // Another account's session is not this one's.
  await fail('00000000-0000-4000-8000-0000000000ff', 'claude.ai did not start.');
  await expect(panel.getByRole('alert')).toHaveCount(0);
  const reason = 'claude.ai did not start: Server execution failed';
  await fail(shown.account.toLowerCase(), reason);
  await expect(panel.getByRole('alert')).toHaveText(reason);
  await panel.getByRole('button', { name: 'Reload', exact: true }).click();
  await expect.poll(async () => (await lastPageRequest(page)).load).not.toBe(shown.load);
  await expect(panel.getByRole('alert')).toHaveCount(0);
  // Closing it still closes it, and its pane hides.
  await close(panel);
  await expect(panels(page)).toHaveCount(0);
  await expect.poll(async () => (await lastPageRequest(page)).bounds).toBeNull();
  await finish(page, run, 'Published.');
});

test('the page asks the claude.ai panes one thing at a time, in order', async ({ page }) => {
  await open(page);
  // An app that takes its time: each request starts only once the one before was answered.
  await page.evaluate(() => {
    const w = window as any,
      answer = w.__TAURI_INTERNALS__.invoke;
    w.paneCalls = [];
    w.__TAURI_INTERNALS__.invoke = async (command: string, args: any, options: any) => {
      if (command !== 'claude_page' && command !== 'close_claude_pages')
        return answer(command, args, options);
      const call = { command, seq: args.request?.seq ?? null, began: performance.now(), ended: 0 };
      w.paneCalls.push(call);
      await new Promise((resolve) => setTimeout(resolve, 60));
      call.ended = performance.now();
      return answer(command, args, options);
    };
  });
  const run = await ask(page, 'Publish the quarterly report');
  await emit(page, run, publish(report, 1));
  const panel = claudeViewer(page);
  await expect(named(panel, 'Quarterly report')).toBeVisible();
  // Another chat and back, then closed: requests come quickly after one another.
  const settings = page.getByRole('button', { name: 'Settings', exact: true });
  await settings.click();
  await settings.click();
  await expect(named(panel, 'Quarterly report')).toBeVisible();
  await close(panel);
  await expect(panels(page)).toHaveCount(0);
  await expect
    .poll(() => page.evaluate(() => (window as any).paneCalls.every((c: any) => c.ended)))
    .toBe(true);
  const calls: { command: string; seq: number | null; began: number; ended: number }[] =
    await page.evaluate(() => (window as any).paneCalls);
  expect(calls.length).toBeGreaterThan(3);
  for (const [index, call] of calls.entries()) {
    if (!index) continue;
    expect(
      call.began,
      `${call.command} began before the one before it ended`,
    ).toBeGreaterThanOrEqual(calls[index - 1].ended);
  }
  const numbered = calls.flatMap((call) => (call.seq === null ? [] : [call.seq]));
  expect(numbered).toEqual([...numbered].sort((a, b) => a - b));
  await finish(page, run, 'Published.');
});

// A rewind closed the chat's artifact (reported 2026-12-26: "On rewind it seems like it's closing the
// opened artifact"): it takes messages back, and an artifact is on claude.ai as it was.
test('a rewind, its undoing and the next message leave a claude.ai artifact as the reader has it', async ({
  page,
}) => {
  await open(page);
  const version = (n: number) => ({ ...report, title: `Report ${n}` });
  const first = await ask(page, 'Publish the quarterly report');
  await emit(page, first, publish(version(1), 1));
  await finish(page, first, 'Published.');
  const second = await ask(page, 'Check its totals');
  await emit(page, second, publish(version(2), 1));
  await finish(page, second, 'Checked.');
  const panel = claudeViewer(page);
  const messages = page.locator('.message');
  await expect(messages).toHaveCount(4);
  await expect(named(panel, 'Report 2')).toBeVisible();
  await expect.poll(async () => (await lastPageRequest(page))?.bounds ?? null).not.toBeNull();
  // Whatever is asked of its pane from now on shows the same loading of it, in its place.
  const shown = await lastPageRequest(page);
  const begins = await page.evaluate(() => (window as any).pageRequests.length);
  const others = () =>
    page.evaluate(
      ({ begins, load }) =>
        (window as any).pageRequests
          .slice(begins)
          .filter((request: any) => request.load !== load || !request.bounds),
      { begins, load: shown.load },
    );
  const stays = async (count: number) => {
    await expect(messages).toHaveCount(count);
    await expect(named(panel, 'Report 2')).toBeVisible();
    await expect(panel).toHaveClass(/docked/);
    // The pane follows its place once a second at the latest.
    await page.waitForTimeout(1100);
    expect(await others()).toEqual([]);
  };
  const rewind = page.getByRole('button', { name: 'Rewind here', exact: true });
  const undo = page.getByRole('button', { name: 'Undo rewind', exact: true });
  await rewind.last().click();
  await expect(undo).toBeEnabled();
  await stays(2);
  await undo.click();
  await expect(undo).toHaveCount(0);
  await stays(4);
  await rewind.last().click();
  await expect(input(page)).toHaveValue('Check its totals');
  const third = await ask(page, 'Check its totals twice');
  await stays(4);
  // What the reply then publishes is news, and loads it again where it is.
  await emit(page, third, publish(version(3), 1));
  await expect(named(panel, 'Report 3')).toBeVisible();
  await expect.poll(async () => (await lastPageRequest(page)).load).not.toBe(shown.load);
  await finish(page, third, 'Checked twice.');
});

test('a page whose reply a rewind takes back runs on beside the chat, until the next reply makes another @webkit', async ({
  page,
}) => {
  await open(page);
  const first = await ask(page, 'Build the counter');
  await emit(page, first, show('counter', 1, 'Counter'));
  await finish(page, first, 'It counts.');
  const count = preview(page).getByRole('button');
  await count.click();
  await count.click();
  await expect(count).toHaveText('2');
  const messages = page.locator('.message');
  await expect(messages).toHaveCount(2);
  await page.getByRole('button', { name: 'Rewind here', exact: true }).click();
  await expect(messages).toHaveCount(0);
  await expect(named(viewer(page), 'Counter')).toBeVisible();
  await expect(viewer(page)).toHaveClass(/docked/);
  await expect(count).toHaveText('2');
  await page.getByRole('button', { name: 'Undo rewind', exact: true }).click();
  await expect(messages).toHaveCount(2);
  await expect(count).toHaveText('2');
  // One closed after a rewind stays closed as that is undone.
  await page.getByRole('button', { name: 'Rewind here', exact: true }).click();
  await expect(messages).toHaveCount(0);
  await expect(count).toHaveText('2');
  const second = await ask(page, 'Build a clock');
  await expect(count).toHaveText('2');
  await emit(page, second, show('clock', 1, 'Clock'));
  await expect(named(viewer(page), 'Clock')).toBeVisible();
  await close(viewer(page));
  await finish(page, second, 'It ticks.');
  await expect(messages).toHaveCount(2);
  await page.getByRole('button', { name: 'Rewind here', exact: true }).click();
  await expect(messages).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo rewind', exact: true }).click();
  await expect(messages).toHaveCount(2);
  await expect(panels(page)).toHaveCount(0);
});

test('the chat stays at the line being read as an artifact opens and closes beside it @webkit', async ({
  page,
}) => {
  await page.addInitScript(() => {
    // A sub-agent's conversation has a width of its own.
    localStorage.setItem('agent-studio.subagent-panel-width', '360');
    // The paragraph at the top of the view, and where it begins from there.
    (window as any).reading = () => {
      const scroll = document.querySelector('.chat-scroll')!;
      const top = scroll.getBoundingClientRect().top;
      const paragraph = [...scroll.querySelectorAll('.prose p')].find(
        (p) => p.getBoundingClientRect().bottom > top + 1,
      )!;
      return {
        paragraph: paragraph.textContent!.match(/^Paragraph \d+/)?.[0],
        offset: Math.round(paragraph.getBoundingClientRect().top - top),
      };
    };
  });
  await open(page);
  // Long enough to wrap, so that a narrower chat moves every line below the first.
  const text = Array.from(
    { length: 60 },
    (_, i) =>
      `Paragraph ${i + 1} of the notes, which goes on for long enough to take more lines once the chat beside an artifact becomes narrower than it was before the panel opened, as it does here.`,
  ).join('\n\n');
  const first = await ask(page, 'Write the notes');
  await finish(page, first, text);
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);
  const run = await ask(page, 'Now draw them');
  await emit(page, run, {
    kind: 'tool',
    tool: {
      id: 'claude:agents',
      name: 'Sub-agents',
      category: 'agent',
      revision: 1,
      status: 'running',
      sources: [],
      agents: [{ id: 'drawer', name: 'Draw the map', status: 'running' }],
    },
  });
  const scroll = page.locator('.chat-scroll');
  const jump = page.getByRole('button', { name: 'Jump to latest', exact: true });
  const reading = () => page.evaluate(() => (window as any).reading());
  const width = () => scroll.evaluate((element) => element.clientWidth);
  // The reader goes to a paragraph, whose second line is then the first in view. An event given
  // reaches the window before the browser reports that they scrolled.
  async function read(paragraph: number, event?: unknown) {
    const before = await scroll.evaluate(
      (element, { paragraph, run, event }) => {
        const box = element.querySelectorAll('.prose p')[paragraph - 1].getBoundingClientRect();
        element.scrollTop += box.top + 24 - element.getBoundingClientRect().top;
        const before = (window as any).reading();
        if (event) (window as any).capabilityRuns[run].emit(event);
        return before;
      },
      { paragraph, run, event },
    );
    expect(before.paragraph).toBe(`Paragraph ${paragraph}`);
    await expect(jump).toBeVisible();
    return async () => {
      await expect.poll(async () => (await reading()).paragraph).toBe(before.paragraph);
      expect(Math.abs((await reading()).offset - before.offset)).toBeLessThanOrEqual(2);
    };
  }

  // Far above the chat's end, and near it, where a wider chat is shorter than the reader's position
  // in the narrower one: the browser then brings them up to its end.
  const wide = await width();
  for (const [paragraph, title] of [
    [20, 'Map'],
    [52, 'Plan'],
  ] as const) {
    const stays = await read(paragraph);
    await emit(page, run, show(title.toLowerCase(), 1, title));
    await expect(named(viewer(page), title)).toBeVisible();
    await expect(viewer(page)).toHaveClass(/docked/);
    await expect.poll(width).toBeLessThan(wide);
    await stays();
    // Nor does a larger window, which makes the chat beside it wider again.
    const narrow = await width();
    await page.setViewportSize({ width: 1900, height: 900 });
    await expect.poll(width).toBeGreaterThan(narrow);
    await stays();
    await page.setViewportSize({ width: 1380, height: 900 });
    await expect.poll(width).toBe(narrow);
    await stays();
    await close(viewer(page));
    await expect.poll(width).toBe(wide);
    await stays();
    // Nor does what the reply writes then move them.
    await emit(page, run, { kind: 'progress', id: title, revision: 1, text: `${title} is drawn.` });
    await expect(page.getByText(`${title} is drawn.`)).toBeAttached();
    await stays();
  }

  // Nor does an artifact that takes the place of a narrower panel as they scroll, in an engine that
  // keeps no place by itself.
  await page.addStyleTag({ content: '.chat-scroll { overflow-anchor: none; }' });
  await page.locator('.reply-footer .progress-toggle', { hasText: 'Sub-agents' }).click();
  await page.getByRole('region', { name: 'Sub-agents' }).getByRole('button').first().click();
  await expect(page.locator('#subagent-panel')).toHaveClass(/docked/);
  const beside = await width();
  expect(beside).toBeLessThan(wide);
  let stays = await read(40, show('chart', 1, 'Chart'));
  await expect(named(viewer(page), 'Chart')).toBeVisible();
  await expect.poll(width).toBeLessThan(beside);
  await stays();
  // Nor one that opens as they leave the end they followed.
  await close(viewer(page));
  await expect.poll(width).toBe(wide);
  await jump.click();
  await expect(jump).toBeHidden();
  stays = await read(30, show('table', 1, 'Table'));
  await expect(named(viewer(page), 'Table')).toBeVisible();
  await expect.poll(width).toBeLessThan(wide);
  await stays();
  await finish(page, run, 'Drawn.');
});

test('a chat in a worktree, started out of sight, has its artifact beside it', async ({ page }) => {
  await mockDesktop(page, 'capabilities');
  await recordPages(page);
  await page.goto('/');
  await page.evaluate(() =>
    localStorage.setItem(
      'test-repository',
      JSON.stringify({
        repository: true,
        current: 'main',
        default: 'main',
        branches: [{ name: 'main' }],
      }),
    ),
  );
  await chooseTestFolder(page);
  const other = await ask(page, 'First chat');
  await finish(page, other, 'Done.');
  await page.getByRole('button', { name: 'New conversation in studio' }).click();
  await page.getByRole('combobox', { name: 'Branch', exact: true }).click();
  await page.getByRole('checkbox', { name: 'Worktree', exact: true }).check();
  await page.keyboard.press('Escape');
  // The reader goes on elsewhere while the worktree is made.
  await page.evaluate(() => ((window as any).holdRepository = ['create']));
  await input(page).fill('Design the page');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Making the worktree…' })).toBeVisible();
  await choose(page, 'First chat');
  await page.evaluate(() => (window as any).releaseRepository());
  const runs = () => page.evaluate(() => Object.keys((window as any).capabilityRuns));
  await expect.poll(async () => (await runs()).length).toBe(2);
  const run = (await runs()).find((id) => id !== other)!;
  await emit(page, run, publish(report, 1));
  await expect(row(page, 'Design the page')).toBeVisible();
  await expect(panels(page)).toHaveCount(0);
  await choose(page, 'Design the page');
  await expect(page.getByRole('img', { name: /^Worktree · / })).toBeVisible();
  await expect(claudeViewer(page)).toHaveClass(/docked/);
  await expect(named(claudeViewer(page), 'Quarterly report')).toBeVisible();
  await expect(row(page, 'Design the page')).toBeFocused();
  await emit(page, run, publish(notes, 1));
  await expect(named(claudeViewer(page), 'Release notes')).toBeVisible();
  await finish(page, run, 'Published both.');
});

test("a comparison's runs stay in view, and each run's artifact is beside its own chat", async ({
  page,
}) => {
  await open(page);
  await page.getByRole('button', { name: 'Compare', exact: true }).click();
  await page.getByRole('group', { name: 'Runs', exact: true }).locator('.compare-add').click();
  await input(page).fill('Build the counter');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  const runs = () => page.evaluate(() => Object.keys((window as any).capabilityRuns ?? {}));
  await expect.poll(async () => (await runs()).length).toBe(2);
  const [first, second] = await runs();
  const comparison = page.getByRole('region', { name: 'Comparison', exact: true });
  await expect(comparison.locator('.comparison-run')).toHaveCount(2);
  await emit(page, first, show('counter', 1, 'Counter one'));
  await emit(page, second, show('counter', 1, 'Counter two'));
  await expect(comparison.getByRole('button', { name: 'Counter two Open HTML' })).toBeVisible();
  await expect(panels(page)).toHaveCount(0);
  await finish(page, first, 'The first counter.');
  await finish(page, second, 'The second counter.');
  await comparison
    .locator('.comparison-run')
    .nth(1)
    .getByRole('button', { name: 'Open chat' })
    .click();
  await expect(named(viewer(page), 'Counter two')).toBeVisible();
  await expect(viewer(page)).toHaveClass(/docked/);
  await page.getByRole('button', { name: 'Back to comparison' }).click();
  await expect(comparison.locator('.comparison-run')).toHaveCount(2);
  await expect(panels(page)).toHaveCount(0);
});

test('where the window shows no claude.ai pages, each opens in the browser once, for the chat on screen', async ({
  page,
}) => {
  await open(page, 'linux');
  const run = await ask(page, 'Publish the quarterly report');
  const card = (title: string) =>
    page.getByRole('button', { name: `${title} Open on claude.ai`, exact: true });
  await emit(page, run, publish(report, 1));
  await expect.poll(() => openedPages(page)).toEqual([report.url]);
  // Another tab for each change would bury the reader: the page they have open shows it.
  await emit(page, run, publish({ ...report, title: 'Annual report' }, 2));
  await expect(card('Annual report')).toBeVisible();
  expect(await openedPages(page)).toEqual([report.url]);
  await emit(page, run, publish(notes, 1));
  await expect.poll(() => openedPages(page)).toEqual([report.url, notes.url]);
  // The browser would cover whatever else the reader does.
  await newChat(page);
  const plan = claudePage(3, 'Launch plan');
  await emit(page, run, publish(plan, 1));
  await row(page, 'Publish the quarterly report').click();
  await expect(card('Launch plan')).toBeVisible();
  expect(await openedPages(page)).toEqual([report.url, notes.url]);
  await expect(panels(page)).toHaveCount(0);
  await finish(page, run, 'All three are published.');
});

test('an image over the chat still closes with Escape once an artifact opened beside it @webkit', async ({
  page,
}) => {
  await open(page);
  const run = await ask(page, 'Show me the screen');
  // A 2×1 PNG: one red and one blue pixel.
  const data =
    'iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAAD0lEQVR4nGP4z8DAwPAfAAcAAf9+CLHQAAAAAElFTkSuQmCC';
  await page.evaluate((data) => {
    (window as any).toolOutputs = {
      toolu_screen: { images: [{ mediaType: 'image/png', data, bytes: 72, width: 2, height: 1 }] },
    };
  }, data);
  await emit(page, run, {
    kind: 'sentfiles',
    sentFiles: {
      id: 'screen',
      revision: 1,
      runId: run,
      toolId: 'toolu_screen',
      files: [
        { index: 0, name: 'screen.png', mediaType: 'image/png', bytes: 72, width: 2, height: 1 },
      ],
    },
  });
  const thumbnail = page.getByRole('button', { name: /^Open image 1/ });
  const image = page.getByRole('dialog', { name: 'Image preview' });
  for (const [title, panel, event] of [
    ['Counter', viewer(page), show('counter', 1, 'Counter')],
    ['Quarterly report', claudeViewer(page), publish(report, 1)],
  ] as const) {
    await thumbnail.click();
    await expect(image).toBeVisible();
    const close = image.getByRole('button', { name: 'Close image preview' });
    await close.focus();
    await emit(page, run, event);
    await expect(panel).toHaveClass(/docked/);
    await expect(panel).toHaveAttribute('open', '');
    // The image stays over everything, with the focus it had.
    expect(await modal(image)).toBe(true);
    await expect(close).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(image).toBeHidden();
    // The artifact stays beside the chat, which takes the next message.
    await expect(named(panel, title)).toBeVisible();
    await input(page).click();
    await expect(input(page)).toBeFocused();
  }
});
