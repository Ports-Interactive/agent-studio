import { test, expect, type Page } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { initialWorkspace, type Message, type Workspace } from '../src/lib/domain';
import { mockDesktop } from './desktop-helper';
import { seedAndPairPwa } from './pwa-helper';

// Made-up replies on the New York clock, where today is Sunday, December 6, at 3:10 PM.
test.use({ timezoneId: 'America/New_York', locale: 'en-US' });
const at = (day: number, hour: number, minute = 0) => Date.UTC(2026, 10, day, hour + 5, minute);
const now = at(36, 15, 10);

type Account = { provider: 'claude' | 'codex'; connectionId: string };
/**
 * Adds a chat of one reply: the dollars or credits it took, its account's weekly limit before and
 * after it, and the minutes it worked, recorded unless an earlier release ran it.
 */
type Reply = (
  account: Account,
  model: string,
  start: number,
  minutes: number,
  amount: number | null,
  options?: { week?: [number, number]; timed?: boolean },
) => void;

function workspaceOf(
  fill: (reply: Reply, accounts: { work: Account; home: Account; codex: Account }) => void,
): Workspace {
  const workspace = initialWorkspace();
  const { fleet } = workspace;
  // The desktop mock's own computer.
  const computerId = '22222222-2222-4222-8222-222222222222';
  const environmentId = '11111111-1111-4111-8111-111111111111';
  fleet.computers.push({ id: computerId, name: 'Desktop' });
  fleet.environments.push({
    id: environmentId,
    computerId,
    name: 'Windows',
    platform: 'windows',
  });
  const connect = (provider: Account['provider'], name: string): Account => {
    const accountId = crypto.randomUUID();
    const connectionId = crypto.randomUUID();
    fleet.accounts.push({ id: accountId, name, provider, purpose: 'personal' });
    fleet.connections.push({ id: connectionId, environmentId, accountId, profile: 'isolated' });
    return { provider, connectionId };
  };
  const work = connect('claude', 'Work');
  const home = connect('claude', 'Home');
  const codex = connect('codex', 'Work');
  connect('claude', 'Spare');

  const reply: Reply = (
    { provider, connectionId },
    model,
    start,
    minutes,
    amount,
    { week, timed = true } = {},
  ) => {
    const runId = crypto.randomUUID();
    const durationMs = minutes * 60_000;
    const createdAt = new Date(start).toISOString();
    const settings = { provider, connectionId, model, reasoning: '', instructions: '' } as const;
    const point = (checkedAt: number, usedPercent: number) => ({
      checkedAt: checkedAt / 1000,
      windows: [{ id: 'weekly', label: 'Weekly', usedPercent, resetsAt: at(37, 8) / 1000 }],
      balance: null,
      extraUsed: null,
      currency: null,
    });
    const [before, after] = week ?? [0, 0];
    const message: Message = {
      id: crypto.randomUUID(),
      role: 'assistant',
      status: amount == null ? 'error' : 'complete',
      ...(amount == null ? { error: 'Connection lost' } : {}),
      createdAt,
      durationMs,
      runId,
      settings,
      blocks: [{ type: 'markdown', text: 'Done.' }],
      usage: {
        input: 1000,
        output: 100,
        model,
        scope: 'reply',
        ...(amount == null
          ? {}
          : provider === 'codex'
            ? { replyCredits: amount }
            : { costUsd: amount, costFrom: 0 }),
      },
      ...(week || amount == null
        ? {
            accountUsage: {
              version: 1,
              revision: 2,
              runId,
              before: point(start, before),
              after: point(start + durationMs, after),
            },
          }
        : {}),
      ...(timed
        ? {
            timeSpent: {
              version: 1,
              revision: 1,
              runId,
              spent: { thinking: durationMs },
              timeline: { kinds: ['thinking'], runs: [0, durationMs] },
            },
          }
        : {}),
    };
    const asked: Message = {
      id: crypto.randomUUID(),
      role: 'user',
      status: 'complete',
      createdAt,
      blocks: [{ type: 'markdown', text: 'Go on' }],
    };
    workspace.conversations.push({
      id: crypto.randomUUID(),
      title: `Chat ${workspace.conversations.length + 1}`,
      titleStatus: 'generated',
      archived: true,
      settings,
      createdAt,
      updatedAt: createdAt,
      messages: [asked, message],
    });
  };
  fill(reply, { work, home, codex });
  return workspace;
}

const spentWorkspace = () =>
  workspaceOf((reply, { work, home, codex }) => {
    // Three weeks ago, before replies recorded the time they worked.
    reply(work, 'claude-opus-5-5', at(10, 10), 60, 40, { timed: false });
    // The 7 days before these: $100.
    reply(work, 'claude-opus-5-5', at(23, 10), 60, 80);
    reply(home, 'claude-fable-5-2', at(24, 14), 30, 20);
    // The last 7 days, Monday to today: $200 and 33 points of the weekly limits.
    reply(work, 'claude-opus-5-5', at(30, 9), 120, 60, { week: [10, 16] });
    reply(home, 'claude-fable-5-2', at(32, 14), 60, 100, { week: [20, 40] });
    reply(codex, 'gpt-6.2-astra', at(34, 22), 30, 250, { week: [5, 9] });
    reply(home, 'claude-fable-5-2', at(35, 9), 5, null, { week: [40, 40] });
    reply(work, 'claude-opus-5-5', at(36, 10), 60, 30, { week: [16, 19] });
  });

/**
 * A week in which Home, whose limit every dollar takes four times as much of, took twice as much at
 * 10 AM as at 8 PM, and Work, always the same, worked only at 10 AM.
 */
const peakWorkspace = () =>
  workspaceOf((reply, { work, home }) => {
    reply(home, 'claude-fable-5-2', at(31, 10), 60, 50, { week: [0, 30] });
    reply(home, 'claude-fable-5-2', at(31, 20), 60, 50, { week: [30, 45] });
    reply(work, 'claude-opus-5-5', at(32, 10), 60, 300, { week: [0, 30] });
    reply(work, 'claude-opus-5-5', at(33, 10), 60, 300, { week: [30, 60] });
    reply(home, 'claude-fable-5-2', at(33, 20), 60, 50, { week: [45, 60] });
  });

async function openDesktop(page: Page, workspace = spentWorkspace()) {
  await mockDesktop(page);
  await page.clock.setFixedTime(now);
  await page.addInitScript((saved) => {
    if (window.top === window && !localStorage.getItem('test-workspace'))
      localStorage.setItem('test-workspace', saved);
  }, JSON.stringify(workspace));
  await page.goto('/');
}

const reportButton = (page: Page) => page.getByRole('button', { name: 'Cost report', exact: true });
const choice = (page: Page, group: string, name: string) =>
  page.getByRole('group', { name: group, exact: true }).getByRole('button', { name, exact: true });
const tile = (page: Page, name: string) =>
  page
    .getByRole('group', { name: 'Measure', exact: true })
    .getByRole('button', { name: new RegExp(`^${name}`) });
const card = (page: Page, name: string) => page.getByRole('region', { name, exact: true });
const row = (page: Page, list: string, name: string) =>
  card(page, list).getByRole('button', { name: new RegExp(`^${name.replace(/[()]/g, '\\$&')}:`) });
/** A list's rows as assistive technology hears them. */
const rows = (page: Page, list: string) =>
  card(page, list)
    .locator('button.row')
    .evaluateAll((found) => found.map((item) => item.getAttribute('aria-label')));
const tip = (page: Page) => page.locator('.tip');
const cell = (page: Page, name: string) => page.getByRole('gridcell', { name, exact: true });

test('the cost report says what each account and model spent, and when @webkit', async ({
  page,
  browserName,
}) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await openDesktop(page);
  const message = page.getByLabel('Message', { exact: true });
  await message.fill('Keep my draft');
  await reportButton(page).click();
  await expect(reportButton(page)).toHaveAttribute('aria-pressed', 'true');

  // The last 7 days beside the 7 before, up to the same time of day.
  await expect(choice(page, 'Period', '7 days')).toHaveAttribute('aria-pressed', 'true');
  await expect(tile(page, 'Estimated cost')).toHaveText(/\$200\s*\+100%/);
  await expect(tile(page, 'Weekly limit')).toContainText('33%');
  // An account connected here that spent nothing is listed too, Gemini's included since its
  // replies are priced from their tokens, and one whose name another agent's account shares says
  // whose it is.
  expect(await rows(page, 'By account')).toEqual([
    'Home: $100, share 50%, change +400%',
    'Work (Claude): $90.00, share 45%, change +13%',
    'Work (Codex): $10.00, share 5%',
    'Spare: $0, share 0%',
    'Gemini CLI login: $0, share 0%',
  ]);
  expect(await rows(page, 'By model')).toEqual([
    'Fable 5.2: $100, share 50%, change +400%',
    'Opus 5.5: $90.00, share 45%, change +13%',
    'GPT-6.2-Astra: $10.00, share 5%',
  ]);
  await expect(page.getByText('1 reply without a cost')).toBeVisible();
  await page.screenshot({ path: `artifacts/cost-report/week-${browserName}.png` });

  // Each day, in parts by account or by model; the arrow keys and the pointer say what it holds.
  const legend = card(page, 'By day').getByRole('listitem');
  await expect(legend).toHaveText(['Home', 'Work (Claude)', 'Work (Codex)']);
  const days = page.getByRole('slider', { name: 'Estimated cost by day', exact: true });
  await days.focus();
  await page.keyboard.press('Home');
  await expect(days).toHaveAttribute(
    'aria-valuetext',
    'Monday, Nov 30: $60.00, Work (Claude) $60.00',
  );
  await expect(tip(page)).toContainText('Monday, Nov 30');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await expect(days).toHaveAttribute('aria-valuetext', 'Wednesday, Dec 2: $100, Home $100');
  await page.keyboard.press('Escape');
  await expect(tip(page)).toHaveCount(0);
  await choice(page, 'Parts', 'Models').click();
  await expect(legend).toHaveText(['Fable 5.2', 'Opus 5.5', 'GPT-6.2-Astra']);

  // A reply's cost goes to the hours it worked: the two of Monday's, and today's at the same time.
  const hours = page.getByRole('slider', { name: 'Estimated cost by hour of the day' });
  await hours.focus();
  await page.keyboard.press('Home');
  for (let hour = 0; hour < 10; hour++) await page.keyboard.press('ArrowRight');
  await expect(hours).toHaveAttribute(
    'aria-valuetext',
    '10:00 AM – 11:00 AM: $60.00, Opus 5.5 $60.00',
  );
  await page.keyboard.press('Escape');
  await expect(cell(page, 'Monday, 9:00 AM – 10:00 AM: $30.00')).toBeVisible();
  await expect(cell(page, 'Monday, 11:00 AM – 12:00 PM: $0')).toBeVisible();
  await cell(page, 'Wednesday, 2:00 PM – 3:00 PM: $100').hover();
  await expect(tip(page)).toContainText('Wednesday, 2:00 PM – 3:00 PM');
  await expect(tip(page).getByRole('listitem', { includeHidden: true })).toHaveText([
    /Fable 5\.2\s*\$100/,
  ]);

  // Choosing an account makes everything else about it, until its chip lets go of it.
  await row(page, 'By account', 'Home').click();
  await expect(row(page, 'By account', 'Home')).toHaveAttribute('aria-pressed', 'true');
  await expect(tile(page, 'Estimated cost')).toHaveText(/\$100\s*\+400%/);
  await expect
    .poll(() => rows(page, 'By model'))
    .toEqual(['Fable 5.2: $100, share 100%, change +400%']);
  expect((await rows(page, 'By account')).length).toBe(5);
  await expect(choice(page, 'Parts', 'Models')).toHaveCount(0);
  await page.getByRole('button', { name: 'Show every account, not only Home' }).click();
  await expect(tile(page, 'Estimated cost')).toContainText('$200');

  // Points of a limit, which an account that never used it has none of.
  await tile(page, 'Weekly limit').click();
  await expect
    .poll(() => rows(page, 'By account'))
    .toEqual([
      'Home: 20%, share 61%',
      'Work (Claude): 9%, share 27%',
      'Work (Codex): 4%, share 12%',
    ]);
  await expect(page.getByText('without a cost')).toHaveCount(0);
  // For every $100, which tells how far each account's limit goes.
  await choice(page, 'Amounts', 'Per $100').click();
  await expect
    .poll(() => rows(page, 'By account'))
    .toEqual([
      'Work (Codex): 40%, full limit $250',
      'Home: 20%, full limit $500',
      'Work (Claude): 10%, full limit $1,000',
    ]);
  await expect(tile(page, 'Weekly limit')).toHaveText(/17%\s*per \$100/);
  // Each took the same at every hour it worked, so no hour is more than normal, far as the accounts
  // are apart.
  await expect(cell(page, 'Monday, 9:00 AM – 10:00 AM: Normal')).toBeVisible();
  await expect(cell(page, 'Wednesday, 2:00 PM – 3:00 PM: Normal')).toBeVisible();
  await expect(cell(page, 'Friday, 10:00 PM – 11:00 PM: Normal')).toBeVisible();
  // Dollars an hour worked, known only since replies record their time.
  await tile(page, 'Estimated cost').click();
  await expect(tile(page, 'Estimated cost')).toHaveText(/\$44\.44\s*per hour/);
  await expect
    .poll(() => rows(page, 'By model'))
    .toEqual([
      'Fable 5.2: $100, hours 1 h, change +150%',
      'Opus 5.5: $30.00, hours 3 h, change −62%',
      'GPT-6.2-Astra: $20.00, hours 0.5 h',
    ]);
  await expect(page.getByText('Hours worked known since')).toHaveCount(0);
  await choice(page, 'Period', '4 weeks').click();
  await expect(card(page, 'By day')).toContainText('Hours worked known since Nov 23');
  await choice(page, 'Amounts', 'Total').click();
  await expect(tile(page, 'Estimated cost')).toContainText('$340');
  // The replies go back too little to compare four weeks with.
  await expect(card(page, 'By account')).not.toContainText('Change');

  // The chat is as it was, and so is the report when it shows again.
  await reportButton(page).click();
  await expect(message).toHaveValue('Keep my draft');
  await message.fill('/costs');
  await message.press('Enter');
  await expect(choice(page, 'Period', '4 weeks')).toHaveAttribute('aria-pressed', 'true');
  // Today, hour by hour.
  await choice(page, 'Period', 'Today').click();
  await expect(tile(page, 'Estimated cost')).toContainText('$30.00');
  const today = page.getByRole('slider', { name: 'Estimated cost by hour', exact: true });
  await today.focus();
  await page.keyboard.press('Home');
  for (let hour = 0; hour < 10; hour++) await page.keyboard.press('ArrowRight');
  await expect(today).toHaveAttribute('aria-valuetext', '10:00 AM – 11:00 AM: $30.00');
  await expect(card(page, 'By hour of the day')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a limit per $100 compares each hour with what its accounts and models normally take @webkit', async ({
  page,
  browserName,
}) => {
  await openDesktop(page, peakWorkspace());
  await reportButton(page).click();
  await tile(page, 'Weekly limit').click();
  await choice(page, 'Amounts', 'Per $100').click();
  const hours = card(page, 'By hour of the day');
  const compared = hours.getByText('Compared with what each account and model normally takes');
  await expect(compared).toBeVisible();

  // Plain, 8 PM would take twice as much as 10 AM, since only Home worked then: 30 points for $100,
  // and 90 for $650. Those dollars normally take 40 and 80.
  const columns = page.getByRole('slider', {
    name: 'Weekly limit per $100, compared with normal, by hour of the day',
    exact: true,
  });
  await columns.focus();
  await page.keyboard.press('Home');
  for (let hour = 0; hour < 10; hour++) await page.keyboard.press('ArrowRight');
  await expect(columns).toHaveAttribute(
    'aria-valuetext',
    '10:00 AM – 11:00 AM: 6% more, 90% for $650',
  );
  await expect(tip(page)).toContainText('6% more');
  for (let hour = 10; hour < 20; hour++) await page.keyboard.press('ArrowRight');
  await expect(columns).toHaveAttribute(
    'aria-valuetext',
    '8:00 PM – 9:00 PM: 7% less, 30% for $100',
  );
  await page.keyboard.press('Escape');
  // One column stands on the line of normal, and the other hangs from it.
  const [more, less] = await hours.locator('.stack').evaluateAll((stacks) =>
    stacks.map((stack) => {
      const { top, bottom } = stack.getBoundingClientRect();
      return { top, bottom };
    }),
  );
  expect(Math.abs(more.bottom - less.top)).toBeLessThan(1);

  await expect(cell(page, 'Tuesday, 10:00 AM – 11:00 AM: 8% more')).toBeVisible();
  await expect(cell(page, 'Tuesday, 8:00 PM – 9:00 PM: 4% less')).toBeVisible();
  await expect(page.getByRole('rowheader', { name: 'Tuesday 4% more' })).toBeVisible();
  // An hour like any other looks different from one without use.
  const shade = (name: string) =>
    cell(page, name).evaluate((element) => getComputedStyle(element).backgroundColor);
  expect(await shade('Wednesday, 10:00 AM – 11:00 AM: Normal')).not.toBe(
    await shade('Wednesday, 11:00 AM – 12:00 PM: not known'),
  );
  await hours.screenshot({ path: `artifacts/cost-report/hours-${browserName}.png` });

  // One account with one model compares by itself.
  await row(page, 'By account', 'Home').click();
  await expect(compared).toHaveCount(0);
  await expect(cell(page, 'Tuesday, 10:00 AM – 11:00 AM: 60%')).toBeVisible();
  await expect(cell(page, 'Tuesday, 8:00 PM – 9:00 PM: 30%')).toBeVisible();
  await row(page, 'By account', 'Home').click();
  await expect(compared).toBeVisible();
  // Points as they are, and dollars, compare with nothing.
  await choice(page, 'Amounts', 'Total').click();
  await expect(compared).toHaveCount(0);
  await expect(cell(page, 'Tuesday, 8:00 PM – 9:00 PM: 15%')).toBeVisible();
  await tile(page, 'Estimated cost').click();
  await choice(page, 'Amounts', 'Per hour worked').click();
  await expect(cell(page, 'Tuesday, 8:00 PM – 9:00 PM: $50.00')).toBeVisible();
  await expect(compared).toHaveCount(0);
});

test('the cost report fits a phone, and its button the narrowest sidebar @webkit', async ({
  page,
  browserName,
}) => {
  await page.setViewportSize({ width: 780, height: 900 });
  await openDesktop(page);
  // The last of the footer's buttons, once the page has loaded.
  await page.getByRole('button', { name: 'Shut down when chats finish' }).waitFor();
  const tools = await page.locator('.sidebar-tools > button').evaluateAll((buttons) =>
    buttons.map((button) => {
      const { top, left, right } = button.getBoundingClientRect();
      return { top, left, right, name: button.getAttribute('aria-label') };
    }),
  );
  expect(tools.map((tool) => tool.name)).toContain('Cost report');
  expect(new Set(tools.map((tool) => tool.top)).size).toBe(1);
  const inside = await page.locator('.sidebar-tools').evaluate((footer) => {
    const { left, right } = footer.getBoundingClientRect();
    return { left, right };
  });
  expect(Math.min(...tools.map((tool) => tool.left))).toBeGreaterThanOrEqual(inside.left);
  expect(Math.max(...tools.map((tool) => tool.right))).toBeLessThanOrEqual(inside.right + 0.5);

  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole('button', { name: 'Open conversations' }).click();
  await reportButton(page).click();
  await expect(tile(page, 'Estimated cost')).toContainText('$200');
  await expect(page.locator('.sidebar')).not.toBeInViewport();
  const overflow = () =>
    page
      .locator('.page-scroll')
      .evaluate((element) =>
        Math.max(
          document.documentElement.scrollWidth - innerWidth,
          element.scrollWidth - element.clientWidth,
        ),
      );
  expect(await overflow()).toBeLessThanOrEqual(0);
  await page.screenshot({ path: `artifacts/cost-report/phone-${browserName}.png` });

  // So do hours compared with normal, whose line starts its name where the days below start theirs.
  await tile(page, 'Weekly limit').click();
  await choice(page, 'Amounts', 'Per $100').click();
  const hours = card(page, 'By hour of the day');
  const left = (text: string) =>
    hours.getByText(text, { exact: true }).evaluate((name) => name.getBoundingClientRect().left);
  expect(Math.abs((await left('Normal')) - (await left('Mon')))).toBeLessThan(2);
  expect(await overflow()).toBeLessThanOrEqual(0);
  await hours.screenshot({ path: `artifacts/cost-report/phone-hours-${browserName}.png` });
});

test('the Viewer shows the same costs from the chats its relay holds', async ({ page }) => {
  test.setTimeout(90_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-cost-report-'));
  const token = 'synthetic-viewer-cost-report-owner-key';
  const server = createRelay({ token, directory, webDirectory: resolve('build') });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  try {
    await page.clock.setFixedTime(now);
    await seedAndPairPwa(page, url, token, spentWorkspace());
    await reportButton(page).click();
    await expect(tile(page, 'Estimated cost')).toHaveText(/\$200\s*\+100%/);
    await expect(tile(page, 'Weekly limit')).toContainText('33%');
    expect(await rows(page, 'By account')).toEqual([
      'Home: $100, share 50%, change +400%',
      'Work (Claude): $90.00, share 45%, change +13%',
      'Work (Codex): $10.00, share 5%',
      'Spare: $0, share 0%',
    ]);
    await choice(page, 'Amounts', 'Per hour worked').click();
    await expect(tile(page, 'Estimated cost')).toContainText('$44.44');
    // The built app's policy lets the limit estimate run beside the window too.
    await expect
      .poll(() => page.workers().map((worker) => worker.url()))
      .toEqual([expect.stringContaining('limit-use.worker')]);
    expect(errors).toEqual([]);
  } finally {
    server.closeAllConnections();
    await new Promise<void>((done) => server.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});
