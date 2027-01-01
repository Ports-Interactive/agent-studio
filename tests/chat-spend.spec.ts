import { test, expect } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { initialWorkspace, settingsFor, type Message, type TokenUsage } from '../src/lib/domain';

for (const provider of ['claude', 'codex'] as const) {
  test(`${provider} chat spend survives history, preserves drafts and stays readable on mobile`, async ({
    page,
  }) => {
    await mockDesktop(page);
    const workspace = initialWorkspace();
    const now = new Date().toISOString(),
      runId = crypto.randomUUID();
    const settings = { ...settingsFor(workspace.preferences), provider };
    const point = {
      checkedAt: 100,
      windows: [{ id: 'weekly', label: 'Weekly', resetsAt: 1000, usedPercent: 10 }],
      balance: null,
      extraUsed: null,
      currency: null,
    };
    workspace.conversations.push({
      id: crypto.randomUUID(),
      title: 'Session spend fixture',
      settings,
      createdAt: now,
      updatedAt: now,
      messages: [
        {
          id: crypto.randomUUID(),
          role: 'user',
          status: 'complete',
          createdAt: now,
          blocks: [{ type: 'markdown', text: 'Check usage' }],
        },
        {
          id: crypto.randomUUID(),
          runId,
          role: 'assistant',
          status: 'complete',
          createdAt: now,
          durationMs: 2000,
          settings,
          blocks: [{ type: 'markdown', text: 'Recorded reply' }],
          usage: {
            input: 12500,
            output: 250,
            costUsd: 0.125,
            scope: 'reply' as const,
            ...(provider === 'codex' ? { sessionCredits: 2.5, sessionCostUsd: 0.125 } : {}),
          },
          accountUsage: {
            version: 1,
            revision: 2,
            runId,
            before: point,
            after: {
              ...point,
              checkedAt: 110,
              windows: [{ ...point.windows[0], usedPercent: 12 }],
            },
          },
        },
      ],
    });
    await page.addInitScript(
      (w) => localStorage.setItem('test-workspace', JSON.stringify(w)),
      workspace,
    );
    await page.goto('/');
    await page.getByRole('tab', { name: /History/ }).click();
    await page.getByRole('button', { name: 'Session spend fixture', exact: true }).click();
    await page.getByLabel('Message', { exact: true }).fill('Keep my draft');
    await page.getByRole('button', { name: /Show context usage details/ }).click();
    const card = page.getByRole('region', { name: 'Chat usage and spend' });
    await expect(card).toContainText('12,500');
    await expect(card).toContainText('$0.125');
    if (provider === 'codex') await expect(card).toContainText('2.5');
    // The reply ran alone on its account, so the 2 points its readings show are its own.
    await expect(card).toContainText('Weekly limit used');
    await expect(card).toContainText('≈ 2%');
    await page.setViewportSize({ width: 390, height: 844 });
    await card.scrollIntoViewIfNeeded();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(
      true,
    );
    await page.screenshot({ path: `artifacts/credits/session-${provider}-mobile.png` });
    await page.keyboard.press('Escape');
    await expect(page.getByLabel('Message', { exact: true })).toHaveValue('Keep my draft');
    // The reply's part of each limit shows beside its time without opening it.
    await expect(page.locator('.limit-share')).toHaveText(['Weekly ≈ 2%']);
    await page.getByRole('button', { name: 'Reply time, usage and cost', exact: true }).click();
    const footer = page.locator('.reply-usage');
    await expect(footer).toContainText(
      provider === 'codex' ? 'Estimated chat credits' : 'Estimated cost (USD)',
    );
    await expect(footer).toContainText('Weekly limit used');
    await expect(footer).toContainText('≈ 2%');
    // Readings without credits or extra usage leave nothing else to show of the account.
    await expect(footer.getByText('Account changes during this reply')).toHaveCount(0);
  });
}

test('older Claude replies label saved running cost totals and leave them out of the chat total', async ({
  page,
}) => {
  await mockDesktop(page);
  const workspace = initialWorkspace();
  const now = new Date().toISOString();
  const settings = { ...settingsFor(workspace.preferences), provider: 'claude' as const };
  const answer = (text: string, usage: Record<string, unknown>) => ({
    id: crypto.randomUUID(),
    runId: crypto.randomUUID(),
    role: 'assistant' as const,
    status: 'complete' as const,
    createdAt: now,
    durationMs: 1000,
    settings,
    blocks: [{ type: 'markdown' as const, text }],
    usage,
  });
  const ask = (text: string) => ({
    id: crypto.randomUUID(),
    role: 'user' as const,
    status: 'complete' as const,
    createdAt: now,
    blocks: [{ type: 'markdown' as const, text }],
  });
  workspace.conversations.push({
    id: crypto.randomUUID(),
    title: 'Running total fixture',
    settings,
    createdAt: now,
    updatedAt: now,
    messages: [
      ask('First'),
      answer('Older reply', { input: 100, output: 10, costUsd: 0.4 }),
      ask('Second'),
      answer('New reply', { input: 50, output: 5, costUsd: 0.05, scope: 'reply' }),
    ],
  });
  await page.addInitScript(
    (w) => localStorage.setItem('test-workspace', JSON.stringify(w)),
    workspace,
  );
  await page.goto('/');
  await page.getByRole('tab', { name: /History/ }).click();
  await page.getByRole('button', { name: 'Running total fixture', exact: true }).click();
  await page.getByRole('button', { name: /Show context usage details/ }).click();
  const card = page.getByRole('region', { name: 'Chat usage and spend' });
  await expect(card).toContainText('$0.05');
  await expect(card).not.toContainText('$0.45');
  await expect(card).toContainText('Incomplete readings');
  await page.keyboard.press('Escape');
  const toggles = page.getByRole('button', { name: 'Reply time, usage and cost', exact: true });
  await toggles.first().click();
  const older = page.locator('.reply-usage').first();
  await expect(older).toContainText('Chat cost so far (USD)');
  await expect(older).toContainText('$0.40');
  await expect(older).toContainText('not an additional charge');
  await toggles.last().click();
  await expect(page.locator('.reply-usage').last()).toContainText('Estimated cost (USD)');
});

test("the open chat's estimated part of each limit is hatched over its bar", async ({ page }) => {
  await mockDesktop(page);
  await page.goto('/');
  await chooseTestFolder(page);
  await page.getByRole('combobox', { name: 'Agent', exact: true }).click();
  await page.getByRole('option', { name: 'Claude', exact: true }).click();
  await page.getByLabel('Message', { exact: true }).fill('Use some of the limits');
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(page.locator('[data-testid="message"][data-status="complete"]')).toHaveCount(2);
  const saved = () =>
    page.evaluate(() => {
      const workspace = JSON.parse(localStorage.getItem('test-workspace') ?? '{}');
      return workspace.conversations?.find(
        (c: { messages: { status: string }[] }) => c.messages.at(-1)?.status === 'complete',
      )?.id as string | undefined;
    });
  await expect.poll(saved).toBeTruthy();
  // The reply read its account before and after it ran, as the app's runner does: the mock reads
  // every limit as resetting in an hour, at 12% of the 5-hour limit and 31% of the week.
  await page.evaluate(
    (id) => {
      const workspace = JSON.parse(localStorage.getItem('test-workspace')!);
      const reply = workspace.conversations
        .find((c: { id: string }) => c.id === id)
        .messages.at(-1);
      const now = Math.floor(Date.now() / 1000);
      const point = (checkedAt: number, fiveHour: number, weekly: number) => ({
        checkedAt,
        windows: [
          { id: '5-hour', label: '5-hour', usedPercent: fiveHour, resetsAt: now + 3600 },
          { id: 'Weekly', label: 'Weekly', usedPercent: weekly, resetsAt: now + 3600 },
        ],
        balance: null,
        extraUsed: null,
        currency: null,
      });
      reply.accountUsage = {
        version: 1,
        revision: 2,
        runId: reply.runId,
        before: point(now - 600, 8, 25),
        after: point(now - 300, 12, 31),
      };
      localStorage.setItem('test-workspace', JSON.stringify(workspace));
    },
    await saved(),
  );
  await page.reload();
  await page.getByRole('tab', { name: /History/ }).click();
  await page.getByRole('button', { name: 'Use some of the limits', exact: true }).click();
  const strip = page.locator('.usage-strip');
  const weekly = strip.getByRole('button', { name: /^Show Weekly usage details/ });
  const share = weekly.locator('.chat-share');
  await expect(share).toHaveAttribute('style', /left: 25%; width: 6%/, { timeout: 10_000 });
  // It is worked out beside the window, which it would hold up (src/lib/limit-thread.ts).
  expect(page.workers().map((worker) => worker.url())).toEqual([
    expect.stringContaining('limit-use.worker'),
  ]);
  await expect(weekly).toHaveAttribute('title', /This chat: ≈ 6%.$/);
  await expect(weekly.getByRole('progressbar')).toHaveAttribute(
    'aria-valuetext',
    /^31% used.* This chat: ≈ 6%\.$/,
  );
  await expect(
    strip.getByRole('button', { name: /^Show 5-hour usage details/ }).locator('.chat-share'),
  ).toHaveAttribute('style', /left: 8%; width: 4%/);
  await page.locator('.usage-panel').screenshot({ path: 'artifacts/limit-use/strip-dark.png' });
  await page.locator('.context-chip').click();
  await expect(page.getByTestId('limit-weekly')).toContainText('This chat ≈ 6%');
  await expect(page.getByTestId('limit-5-hour')).toContainText('This chat ≈ 4%');
  const chat = page.getByRole('region', { name: 'Chat usage and spend' });
  await expect(chat).toContainText('5-hour limit used');
  await expect(chat).toContainText('≈ 4%');
  await expect(chat).toContainText('Weekly limit used');
  await expect(chat).toContainText('≈ 6%');
  await page.locator('#usage-details').screenshot({ path: 'artifacts/limit-use/details-dark.png' });
  await page.evaluate(() => (document.documentElement.dataset.theme = 'light'));
  await page
    .locator('#usage-details')
    .screenshot({ path: 'artifacts/limit-use/details-light.png' });
  await page.keyboard.press('Escape');
  await page.locator('.usage-panel').screenshot({ path: 'artifacts/limit-use/strip-light.png' });
  await expect(page.locator('.limit-share')).toHaveText(['5-hour ≈ 4%', 'Weekly ≈ 6%']);
  await expect(page.locator('.limit-share').first()).toHaveAttribute('title', '5-hour limit used');
  await page.getByRole('button', { name: 'Reply time, usage and cost', exact: true }).click();
  const footer = page.locator('.reply-usage');
  await expect(footer).toContainText('Weekly limit used');
  await expect(footer).toContainText('≈ 6%');
  await page.locator('.reply-footer').screenshot({ path: 'artifacts/limit-use/reply-light.png' });
});

test("a Codex reply's footer counts what its own turn added to its thread's running totals", async ({
  page,
}) => {
  await mockDesktop(page);
  const workspace = initialWorkspace();
  const now = new Date().toISOString();
  const settings = { ...settingsFor(workspace.preferences), provider: 'codex' as const };
  const ask = (text: string) => ({
    id: crypto.randomUUID(),
    role: 'user' as const,
    status: 'complete' as const,
    createdAt: now,
    blocks: [{ type: 'markdown' as const, text }],
  });
  const answer = (text: string, usage: Record<string, unknown>) => ({
    id: crypto.randomUUID(),
    runId: crypto.randomUUID(),
    role: 'assistant' as const,
    status: 'complete' as const,
    createdAt: now,
    durationMs: 1000,
    settings,
    blocks: [{ type: 'markdown' as const, text }],
    usage,
  });
  workspace.conversations.push({
    id: crypto.randomUUID(),
    title: 'Codex totals fixture',
    settings,
    createdAt: now,
    updatedAt: now,
    messages: [
      ask('First'),
      // Saved before replies kept their own counts: the thread's totals so far.
      answer('First reply', { input: 40_000, cachedInput: 30_000, output: 1_200, scope: 'reply' }),
      ask('Second'),
      answer('Second reply', {
        input: 100_000,
        cachedInput: 85_000,
        output: 2_000,
        scope: 'reply',
      }),
      ask('Third'),
      // A thread of its own, as after a rewind, its runner counting the reply's own beside it.
      answer('Third reply', {
        input: 30_000,
        cachedInput: 25_000,
        output: 600,
        reasoningOutput: 200,
        scope: 'reply',
        own: { input: 30_000, cachedInput: 25_000, output: 600, reasoningOutput: 200 },
      }),
    ],
  });
  await page.addInitScript(
    (w) => localStorage.setItem('test-workspace', JSON.stringify(w)),
    workspace,
  );
  await page.goto('/');
  await page.getByRole('tab', { name: /History/ }).click();
  await page.getByRole('button', { name: 'Codex totals fixture', exact: true }).click();
  const toggles = page.getByRole('button', { name: 'Reply time, usage and cost', exact: true });
  const value = (footer: import('@playwright/test').Locator, label: string) =>
    footer
      .locator('dl > div')
      .filter({ has: page.getByText(label, { exact: true }) })
      .locator('dd');
  const footers = page.locator('.reply-usage');
  await toggles.nth(1).click();
  await expect(value(footers.nth(1), 'Input tokens')).toHaveText('60,000');
  await expect(value(footers.nth(1), 'Cached input tokens')).toHaveText('55,000');
  await expect(value(footers.nth(1), 'Output tokens')).toHaveText('800');
  await toggles.nth(2).click();
  await expect(value(footers.nth(2), 'Input tokens')).toHaveText('30,000');
  await expect(value(footers.nth(2), 'Reasoning tokens')).toHaveText('200');
  await page.getByRole('button', { name: /Show context usage details/ }).click();
  // The chat's tokens add up each reply's own: 40,000, 60,000 and 30,000.
  await expect(page.getByRole('region', { name: 'Chat usage and spend' })).toContainText('130,000');
});

test("a Claude reply that saved a resumed session's total shows what it cost by itself", async ({
  page,
}) => {
  await mockDesktop(page);
  const workspace = initialWorkspace();
  const settings = { ...settingsFor(workspace.preferences), provider: 'claude' as const };
  const hoursAgo = (hours: number) => new Date(Date.now() - hours * 3_600_000).toISOString();
  const turn = (text: string, createdAt: string, usage: TokenUsage): Message[] => [
    {
      id: crypto.randomUUID(),
      role: 'user',
      status: 'complete',
      createdAt,
      blocks: [{ type: 'markdown', text }],
    },
    {
      id: crypto.randomUUID(),
      runId: crypto.randomUUID(),
      role: 'assistant',
      status: 'complete',
      createdAt,
      durationMs: 60_000,
      settings,
      blocks: [{ type: 'markdown', text: `${text} reply` }],
      usage: { ...usage, model: 'claude-opus-5-5', scope: 'reply' },
    },
  ];
  workspace.conversations.push({
    id: crypto.randomUUID(),
    title: 'Resumed total fixture',
    settings,
    createdAt: hoursAgo(50),
    updatedAt: hoursAgo(1),
    messages: [
      ...turn('First', hoursAgo(50), { input: 50_000, output: 5_000, costUsd: 0.5 }),
      // A day later its CLI was gone, and the next one went on from the session's total.
      ...turn('Second', hoursAgo(26), { input: 75_000, output: 5_000, costUsd: 1.2 }),
      // Saved since with the total its cost was counted from.
      ...turn('Third', hoursAgo(1), { input: 25_000, output: 5_000, costUsd: 0.3, costFrom: 1.2 }),
    ],
  });
  await page.addInitScript(
    (w) => localStorage.setItem('test-workspace', JSON.stringify(w)),
    workspace,
  );
  await page.goto('/');
  await page.getByRole('tab', { name: /History/ }).click();
  await page.getByRole('button', { name: 'Resumed total fixture', exact: true }).click();
  const toggles = page.getByRole('button', { name: 'Reply time, usage and cost', exact: true });
  for (const [index, cost] of ['$0.50', '$0.70', '$0.30'].entries()) {
    await toggles.nth(index).click();
    await expect(
      page
        .locator('.reply-usage')
        .nth(index)
        .locator('dl > div')
        .filter({ has: page.getByText('Estimated cost (USD)', { exact: true }) })
        .locator('dd'),
    ).toHaveText(cost);
  }
  await page.getByRole('button', { name: /Show context usage details/ }).click();
  await expect(page.getByRole('region', { name: 'Chat usage and spend' })).toContainText('$1.50');
});
