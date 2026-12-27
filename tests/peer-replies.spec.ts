import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';

// A message another chat's agent sent a chat whose reply had ended reached the chat's parked CLI,
// which answered it in a turn nobody saw (2026-12-07: "neither saw on the receiving chat that
// they received a message, only that they sent one back"). That turn is now a reply of the chat,
// below the message (src-tauri/core/src/peer_replies.rs, src/lib/peer-replies.ts).

const saved = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-workspace') ?? 'null'));

const peerText = (from: string, text: string) =>
  `\n\nMessage from another chat (earlier context):\n${JSON.stringify({ from, text })}`;

/** Sends a first message and waits for its reply to complete. */
async function answeredChat(page: Page, text: string) {
  await page.getByLabel('Message', { exact: true }).fill(text);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect
    .poll(async () => (await saved(page))?.conversations[0]?.messages.at(-1)?.status)
    .toBe('complete');
  return (await saved(page)).conversations[0];
}

/** What the computer reports as a chat's parked CLI begins a turn for another chat's message. */
async function peerReply(page: Page, conversationId: string, name: string, text: string) {
  const runId = crypto.randomUUID();
  await page.evaluate(
    ({ runId, conversationId, name, text }) => {
      localStorage.setItem('test-live-runs', JSON.stringify([{ runId, conversationId }]));
      (window as any).emitTauriEvent('studio-peer-reply', {
        runId,
        conversationId,
        peer: { name, text, at: Date.now() },
      });
    },
    { runId, conversationId, name, text },
  );
  return runId;
}

/** What the computer reports as a chat's parked CLI begins a turn for its background work. */
async function reportReply(page: Page, conversationId: string, kind: string, text: string) {
  const runId = crypto.randomUUID();
  await page.evaluate(
    ({ runId, conversationId, kind, text }) => {
      localStorage.setItem('test-live-runs', JSON.stringify([{ runId, conversationId }]));
      (window as any).emitTauriEvent('studio-peer-reply', {
        runId,
        conversationId,
        report: { kind, text, at: Date.now() },
      });
    },
    { runId, conversationId, kind, text },
  );
  return runId;
}

const finish = (page: Page, runId: string, text: string) =>
  page.evaluate(
    ({ runId, text }) => {
      (window as any).emitFollowed(runId, { kind: 'text', text });
      (window as any).endFollowed(runId, 'complete');
    },
    { runId, text },
  );

test('a message another chat sent shows in the chat with the reply that answers it', async ({
  page,
}) => {
  await mockDesktop(page);
  await page.goto('/');
  const chat = await answeredChat(page, 'Build the inventory screen');

  const runId = await peerReply(page, chat.id, 'Fix the build', 'Your build passed on main.');
  const message = page.locator('.message').filter({ hasText: 'Your build passed on main.' });
  await expect(message.locator('.message-heading')).toContainText('Fix the build');
  // Another chat's, never the user's: no bubble at the user's edge, and nothing to rewind to.
  await expect(message).not.toHaveClass(/\buser\b/);
  await expect(message.getByRole('button', { name: 'Rewind here' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();
  expect(await page.evaluate(() => (window as any).followed)).toEqual([runId]);

  await finish(page, runId, 'Thanks, I will run the tests.');
  await expect(page.locator('.message:not(.user)').last()).toContainText(
    'Thanks, I will run the tests.',
  );
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);
  await expect
    .poll(async () => (await saved(page)).conversations[0].messages.slice(2))
    .toMatchObject([
      { role: 'user', fromChat: { name: 'Fix the build' }, status: 'complete' },
      { role: 'assistant', runId, status: 'complete' },
    ]);

  // The next message's history names it as another chat's.
  await page.getByLabel('Message', { exact: true }).fill('Good, go on');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect
    .poll(() =>
      page.evaluate(() => JSON.parse(localStorage.getItem('test-last-request') ?? '{}').messages),
    )
    .toEqual([
      { role: 'user', text: 'Build the inventory screen' },
      { role: 'assistant', text: expect.any(String) },
      { role: 'user', text: peerText('Fix the build', 'Your build passed on main.') },
      { role: 'assistant', text: 'Thanks, I will run the tests.' },
      { role: 'user', text: 'Good, go on' },
    ]);
});

// The app tells of the turn for a second message once the reply to the first is saved, whose end may
// come to the window after that (2026-12-27).
test('a turn that begins as the reply before it is stopped runs on', async ({ page }) => {
  await mockDesktop(page);
  await page.goto('/');
  const chat = await answeredChat(page, 'Rest');
  const first = await peerReply(page, chat.id, 'Builder', 'First: kiwi?');
  const stop = page.getByRole('button', { name: 'Stop response' });
  await stop.click();
  const second = await peerReply(page, chat.id, 'Builder', 'Second: lime?');
  await expect.poll(() => page.evaluate(() => (window as any).followed)).toEqual([first, second]);
  await page.evaluate((run) => (window as any).endFollowed(run, 'cancelled'), first);
  await expect
    .poll(async () => (await saved(page)).conversations[0].messages.map((m: any) => m.status))
    .toEqual(['complete', 'complete', 'complete', 'cancelled', 'complete', 'running']);
  await expect(stop).toBeVisible();
  await finish(page, second, 'Yes, lime too.');
  await expect(page.locator('.message:not(.user)').last()).toContainText('Yes, lime too.');
  await expect
    .poll(async () => (await saved(page)).conversations[0].messages.at(-1).status)
    .toBe('complete');
  const stopped = await page.evaluate(() => (window as any).cancelCalls);
  expect(stopped.map(({ runId }: { runId: string }) => runId)).toEqual([first]);
});

test('a chat in History that another chat writes to comes back to Active', async ({ page }) => {
  await mockDesktop(page);
  await page.goto('/');
  const chat = await answeredChat(page, 'Review the save system');
  await page.getByRole('button', { name: 'Move to history', exact: true }).click();
  await expect.poll(async () => (await saved(page)).conversations[0].archived).toBe(true);

  const runId = await peerReply(page, chat.id, 'Benchmark', 'The benchmark is done.');
  await expect.poll(async () => (await saved(page)).conversations[0].archived).toBeFalsy();
  await expect(page.getByRole('tab', { name: /^Active/ })).toContainText('1');
  await finish(page, runId, 'I will read the results.');
  await page.getByRole('tab', { name: /^Active/ }).click();
  await page
    .locator('.conversation-item')
    .filter({ hasNotText: 'New conversation' })
    .first()
    .click();
  await expect(
    page.locator('.message').filter({ hasText: 'The benchmark is done.' }),
  ).toBeVisible();
  await expect(page.locator('.message:not(.user)').last()).toContainText(
    'I will read the results.',
  );
});

// 2026-12-16: an agent fixed a review, pushed it and ended its watch in turns its CLI began by
// itself for its Monitor's events and its commands' ends, which nobody saw ("Show them as
// replies").
test('a turn the chat began for its background work shows as a reply under what reported', async ({
  page,
}) => {
  await mockDesktop(page);
  await page.goto('/');
  const chat = await answeredChat(page, 'Watch the pull request');
  const text = 'Background command "Follow the CI checks" completed (exit code 0)';
  const runId = await reportReply(page, chat.id, 'command', text);
  const line = page.getByTestId('work-report');
  await expect(line).toHaveText(text);
  // No message of the user's: no bubble at the user's edge, and nothing to rewind to.
  const report = page.locator('.message').filter({ has: line });
  await expect(report).not.toHaveClass(/\buser\b/);
  await expect(report.getByRole('button', { name: 'Rewind here' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();
  expect(await page.evaluate(() => (window as any).followed)).toEqual([runId]);

  await finish(page, runId, 'CI is green; the pull request is ready to merge.');
  await expect(page.locator('.message:not(.user)').last()).toContainText(
    'CI is green; the pull request is ready to merge.',
  );
  await expect
    .poll(async () => (await saved(page)).conversations[0].messages.slice(2))
    .toMatchObject([
      { role: 'user', fromWork: { kind: 'command' }, status: 'complete' },
      { role: 'assistant', runId, status: 'complete' },
    ]);

  // The next message's history names it as a report.
  await page.getByLabel('Message', { exact: true }).fill('Merge it');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect
    .poll(() =>
      page.evaluate(() => JSON.parse(localStorage.getItem('test-last-request') ?? '{}').messages),
    )
    .toEqual([
      { role: 'user', text: 'Watch the pull request' },
      { role: 'assistant', text: expect.any(String) },
      {
        role: 'user',
        text: `\n\nBackground work reported (earlier context):\n${JSON.stringify({ text })}`,
      },
      { role: 'assistant', text: 'CI is green; the pull request is ready to merge.' },
      { role: 'user', text: 'Merge it' },
    ]);
});

test('a reload of the window takes up a report’s reply once', async ({ page }) => {
  await mockDesktop(page);
  await page.goto('/');
  const chat = await answeredChat(page, 'Watch the build');
  const runId = crypto.randomUUID();
  await page.evaluate(
    ({ runId, conversationId }) => {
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
        JSON.stringify([
          {
            runId,
            conversationId,
            report: { kind: 'monitor', text: 'Monitor event: "Build failures"', at: Date.now() },
            events: [{ kind: 'text', text: 'The build failed on a missing file.' }],
            end: 'complete',
          },
        ]),
      );
    },
    { runId, conversationId: chat.id },
  );
  await page.reload();
  await page.locator('.conversation-item').first().click();
  await expect(page.getByTestId('work-report')).toHaveText(['Monitor event: "Build failures"']);
  await expect(page.locator('.message:not(.user)').last()).toContainText(
    'The build failed on a missing file.',
  );
  await expect
    .poll(async () => (await saved(page)).conversations[0].messages.slice(2))
    .toMatchObject([
      { role: 'user', fromWork: { kind: 'monitor' } },
      { role: 'assistant', runId, status: 'complete' },
    ]);
  expect(await page.evaluate(() => (window as any).followed)).toEqual([runId]);
});

test('a reload of the window takes up such a reply once', async ({ page }) => {
  await mockDesktop(page);
  await page.goto('/');
  const chat = await answeredChat(page, 'Draft the release notes');
  const runId = crypto.randomUUID();

  // The turn began while the window reloaded: the app lists it with its message.
  await page.evaluate(
    ({ runId, conversationId }) => {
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
        JSON.stringify([
          {
            runId,
            conversationId,
            peer: { name: 'Changelog', text: 'Add the beta channel.', at: Date.now() },
            events: [{ kind: 'text', text: 'Added it to the notes.' }],
            end: 'complete',
          },
        ]),
      );
    },
    { runId, conversationId: chat.id },
  );
  await page.reload();
  await page.locator('.conversation-item').first().click();
  await expect(page.locator('.message').filter({ hasText: 'Add the beta channel.' })).toHaveCount(
    1,
  );
  await expect(page.locator('.message:not(.user)').last()).toContainText('Added it to the notes.');
  await expect
    .poll(async () => (await saved(page)).conversations[0].messages.slice(2))
    .toMatchObject([
      { role: 'user', fromChat: { name: 'Changelog' } },
      { role: 'assistant', runId, status: 'complete' },
    ]);
  expect(await page.evaluate(() => (window as any).followed)).toEqual([runId]);
});
