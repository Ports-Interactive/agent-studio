import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { read, stands } from './row-helper';

// Compacting an idle Claude chat before its prompt cache expires (src/lib/idle-compact.ts).
const minute = 60_000;

async function pick(page: Page, label: string, name: string) {
  await page.getByRole('combobox', { name: label, exact: true }).click();
  await page.getByRole('option', { name, exact: true }).click();
}
const midday = () => {
  const time = new Date();
  time.setHours(12, 0, 0, 0);
  return time;
};
const runRequests = (page: Page) =>
  page.evaluate(
    () =>
      ((window as any).runRequests ?? []) as {
        runId: string;
        conversationId: string;
        compact?: boolean;
        messages: any[];
      }[],
  );
const savedChat = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-workspace')!).conversations[0]);
const notices = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-notices') ?? '[]') as unknown[]);
const emit = (page: Page, event: unknown) =>
  page.evaluate((e) => (window as any).emitCapability(e), event);

// A Claude reply whose latest request read and wrote the hour's cache with this much context.
async function longReply(page: Page, contextInput = 250_000) {
  await page.getByLabel('Message', { exact: true }).fill('Map the dungeon');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await page.waitForFunction(() => typeof (window as any).emitCapability === 'function');
  const at = await page.evaluate(() => new Date().toISOString());
  await emit(page, {
    kind: 'usage',
    revision: 1,
    scope: 'reply',
    contextInput,
    model: 'claude-opus-5-5',
    cache: { at, ttl: 3600 },
  });
  await emit(page, { kind: 'text', text: 'The dungeon is mapped.' });
  await page.evaluate(() => (window as any).finishCapabilities('complete'));
  await expect(page.locator('[data-testid="message"]').last()).toHaveAttribute(
    'data-status',
    'complete',
  );
}

const choice = 'Compact idle Claude chats before their cache expires';

test('an idle Claude chat compacts before its prompt cache expires, without an alert', async ({
  page,
}) => {
  await page.clock.install({ time: midday() });
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  const settings = page.getByRole('button', { name: 'Settings', exact: true });
  await settings.click();
  await expect(page.getByRole('combobox', { name: choice, exact: true })).toContainText('Off');
  await pick(page, choice, 'From 200K tokens');
  await expect
    .poll(() =>
      page.evaluate(
        () => JSON.parse(localStorage.getItem('test-workspace')!).preferences.idleCompactTokens,
      ),
    )
    .toBe(200_000);
  await page.screenshot({ path: 'artifacts/idle-compact/settings.png' });
  await settings.click();
  await chooseTestFolder(page);
  await pick(page, 'Agent', 'Claude');
  await longReply(page);

  // The usage panel says when the cache lapses and when the chat compacts before then.
  await page.getByRole('button', { name: /Show context usage details/ }).click();
  await expect(page.getByTestId('prompt-cache')).toHaveText(/^Prompt cache until \d/);
  await expect(page.getByTestId('idle-compact')).toHaveText(/^Compacts at \d.+ if idle$/);
  await page.screenshot({ path: 'artifacts/idle-compact/usage-panel.png' });
  await page.getByRole('button', { name: 'Close usage details' }).click();
  const before = await savedChat(page);

  // Away from the chat, where its alerts would show.
  await settings.click();
  const alerts = (await notices(page)).length;
  await page.clock.fastForward(53 * minute);
  expect(await runRequests(page)).toHaveLength(1);
  await page.clock.fastForward(2 * minute);
  await expect.poll(() => runRequests(page).then((requests) => requests.length)).toBe(2);
  const request = (await runRequests(page))[1];
  expect(request.compact).toBe(true);
  expect(request.messages.at(-1)).toEqual({ role: 'user', text: '/compact' });
  // The chat still waits for its reader, so the pending count stays as it was.
  expect(await page.evaluate(() => localStorage.getItem('test-badge-count'))).toBe('1');
  // Its row shows the compaction in grey, mark and time, since no reply of the user's is at work
  // (requested 2026-12-20: "only the auto idle compaction should be gray").
  const muted = await page.evaluate(() => {
    const probe = document.body.appendChild(document.createElement('span'));
    probe.style.color = 'var(--text-muted)';
    const color = getComputedStyle(probe).color;
    probe.remove();
    return color;
  });
  const row = page.locator('.conversation-item').first();
  await expect(row.locator('.conversation-compacting')).toHaveCSS('color', muted);
  await expect(row.locator('span.conversation-running')).toHaveCSS('color', muted);
  // Nor does the row step back: it is its user's turn there still.
  await expect.poll(() => stands(row)).toEqual(read);
  await page.evaluate(() => {
    const w = window as any;
    w.emitCapability({
      kind: 'compaction',
      compaction: {
        id: 'c1',
        revision: 1,
        status: 'complete',
        trigger: 'manual',
        preTokens: 250000,
        postTokens: 9000,
      },
    });
    // What the compacted context holds, as the CLI counts it once the reply asks.
    w.emitCapability({
      kind: 'usage',
      revision: 1,
      scope: 'reply',
      contextInput: 31000,
      model: 'claude-opus-5-5',
      compactWindow: 400000,
      compactAt: 367000,
    });
    w.emitCapability({ kind: 'text', text: 'Context compacted.' });
    w.finishCapabilities('complete');
  });
  await expect
    .poll(() => savedChat(page).then((chat) => chat.messages.at(-1).status))
    .toBe('complete');
  // No alert, no unread mark, and the chat keeps its place in its list.
  expect(await notices(page)).toHaveLength(alerts);
  expect(await page.evaluate(() => localStorage.getItem('test-badge-count'))).toBe('1');
  await expect(page.locator('.sidebar .conversation-finished')).toHaveCount(0);
  const after = await savedChat(page);
  expect(after.updatedAt).toBe(before.updatedAt);
  expect(after.messages.map((m: any) => [m.role, !!m.idleCompact, !!m.compact])).toEqual([
    ['user', false, false],
    ['assistant', false, false],
    ['user', true, false],
    ['assistant', true, true],
  ]);

  // The chat shows Agent Studio's own compaction as one grey row, never as a message of the
  // user's nor as a reply with a heading, answer and footer (requested 2026-12-20).
  await settings.click();
  const compaction = page.getByLabel('Context compaction');
  await expect(compaction).toHaveText('Compacted while idle · 250K → 31K tokens');
  await expect(compaction).toHaveAttribute('title', /Compacted before the prompt cache expired/);
  await expect(compaction).toHaveCSS('color', muted);
  await expect(page.locator('.message.absorbed')).toBeHidden();
  await expect(page.locator('.message.continued')).toHaveCount(0);
  await expect(page.locator('.message.user')).toHaveCount(1);
  // The meter shows what the compacted context holds, rather than nothing until the next message.
  await expect(page.getByRole('button', { name: /Show context usage details/ })).toContainText(
    '31K / 400K',
  );
  await page.screenshot({ path: 'artifacts/idle-compact/compacted.png' });
  // Nothing was cached after the compaction, so nothing compacts again.
  await page.getByRole('button', { name: /Show context usage details/ }).click();
  await expect(page.getByTestId('prompt-cache')).toHaveCount(0);
  await expect(page.getByTestId('idle-compact')).toHaveCount(0);
  await page.clock.fastForward(10 * minute);
  await page.clock.fastForward(50 * minute);
  expect(await runRequests(page)).toHaveLength(2);
});

test('an idle chat stays as it is unless Settings turned compaction on, or below its size', async ({
  page,
}) => {
  await page.clock.install({ time: midday() });
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
  await pick(page, 'Agent', 'Claude');
  await longReply(page);
  await page.getByRole('button', { name: /Show context usage details/ }).click();
  // The cache shows wherever the reply says how long it lasts.
  await expect(page.getByTestId('prompt-cache')).toHaveText(/^Prompt cache until \d/);
  await expect(page.getByTestId('idle-compact')).toHaveCount(0);
  await page.clock.fastForward(55 * minute);
  await page.clock.fastForward(minute);
  expect(await runRequests(page)).toHaveLength(1);
  // The hour since the request ends.
  await page.clock.fastForward(5 * minute);
  await expect(page.getByTestId('prompt-cache')).toHaveText('Prompt cache expired');

  // On, from 300K: a chat of 250K stays as it is.
  const settings = page.getByRole('button', { name: 'Settings', exact: true });
  await settings.click();
  await pick(page, 'Compact idle Claude chats before their cache expires', 'From 300K tokens');
  await settings.click();
  await page.getByLabel('Message', { exact: true }).fill('Add a second floor');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect.poll(() => runRequests(page).then((requests) => requests.length)).toBe(2);
  const at = await page.evaluate(() => new Date().toISOString());
  await emit(page, {
    kind: 'usage',
    revision: 1,
    scope: 'reply',
    contextInput: 250_000,
    model: 'claude-opus-5-5',
    cache: { at, ttl: 3600 },
  });
  await emit(page, { kind: 'text', text: 'Added.' });
  await page.evaluate(() => (window as any).finishCapabilities('complete'));
  await page.clock.fastForward(55 * minute);
  await page.clock.fastForward(minute);
  expect(await runRequests(page)).toHaveLength(2);
});

test('a question folded away stays on the row of a chat that compacts by itself', async ({
  page,
}) => {
  await page.clock.install({ time: midday() });
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  const settings = page.getByRole('button', { name: 'Settings', exact: true });
  await settings.click();
  await pick(page, choice, 'From 200K tokens');
  await settings.click();
  await chooseTestFolder(page);
  await pick(page, 'Agent', 'Claude');
  await page.getByLabel('Message', { exact: true }).fill('Map the dungeon');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  const runs = async (count: number) => {
    await expect.poll(() => runRequests(page).then((all) => all.length)).toBe(count);
    return runRequests(page);
  };
  const tells = (runId: string, event: unknown) =>
    page.evaluate(({ runId, event }) => (window as any).capabilityRuns[runId].emit(event), {
      runId,
      event,
    });
  const [mine] = await runs(1);
  await page.evaluate((call) => (window as any).emitTauriEvent('studio-workflow-call', call), {
    id: crypto.randomUUID(),
    runId: mine.runId,
    conversationId: mine.conversationId,
    connectionId: null,
    tool: 'chat_start',
    input: { title: 'Review of the map', message: 'Review it.' },
    mission: null,
  });
  const [, review] = await runs(2);
  await tells(review.runId, {
    kind: 'question',
    question: {
      id: crypto.randomUUID(),
      revision: 1,
      status: 'pending',
      questions: [
        {
          id: 'floor',
          header: 'Floor',
          question: 'Which floor?',
          multiSelect: false,
          options: [{ label: 'The first', description: '' }],
        },
      ],
    },
  });
  const at = await page.evaluate(() => new Date().toISOString());
  await tells(mine.runId, {
    kind: 'usage',
    revision: 1,
    scope: 'reply',
    contextInput: 250_000,
    model: 'claude-opus-5-5',
    cache: { at, ttl: 3600 },
  });
  await tells(mine.runId, { kind: 'text', text: 'The dungeon is mapped.' });
  await page.evaluate(
    (runId) => (window as any).capabilityRuns[runId].finish('complete'),
    mine.runId,
  );
  const entry = page.locator('.conversation-entry').filter({ hasText: 'Map the dungeon' });
  await entry.getByRole('button', { name: /: sub-chats$/ }).click();
  const row = entry.locator('.conversation-item');
  await expect(row.locator('.conversation-waiting .row-tag')).toBeVisible();
  await page.clock.fastForward(55 * minute);
  await runs(3);
  expect((await runRequests(page))[2].compact).toBe(true);
  await expect(row).toHaveAccessibleName(/Review of the map waits for you/);
  await expect(row.locator('.conversation-compacting')).toHaveCount(0);
  await expect(row.locator('.conversation-waiting .row-tag')).toBeVisible();
});
