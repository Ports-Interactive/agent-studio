import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';

// Chats agents start (docs/CAPABILITIES.md, Chats agents start; src/lib/started-chats.ts), on the
// desktop mock, whose replies wait until a test finishes them: a chat's agent starts others with
// chat_start, which lie under its row, and goes on with what they bring.

type Request = {
  runId: string;
  conversationId: string;
  agent: { provider: string; model: string; instructions: string };
  messages: { role: string; text: string }[];
};
const requests = (page: Page) =>
  page.evaluate(() => ((window as any).runRequests ?? []) as Request[]);
/** The nth reply asked for, once it was. */
async function request(page: Page, index: number) {
  await expect.poll(async () => (await requests(page)).length).toBeGreaterThan(index);
  return (await requests(page))[index];
}
/** Ends a reply the mock holds, with its answer. */
async function reply(page: Page, runId: string, text: string, status = 'complete') {
  await page.evaluate(
    ({ runId, text, status }) => {
      const run = (window as any).capabilityRuns[runId];
      run.emit({ kind: 'text', text });
      run.finish(status);
    },
    { runId, text, status },
  );
}
const ask = (page: Page, runId: string) =>
  page.evaluate(
    (runId) =>
      (window as any).capabilityRuns[runId].emit({
        kind: 'question',
        question: {
          id: crypto.randomUUID(),
          revision: 1,
          status: 'pending',
          questions: [
            {
              id: 'branch',
              header: 'Branch',
              question: 'Which branch?',
              multiSelect: false,
              options: [{ label: 'main', description: '' }],
            },
          ],
        },
      }),
    runId,
  );
/** Sends a tool call as the host would, without waiting for its answer. */
async function emitCall(page: Page, from: Request, tool: string, input: unknown) {
  const id = crypto.randomUUID();
  await page.evaluate((call) => (window as any).emitTauriEvent('studio-workflow-call', call), {
    id,
    runId: from.runId,
    conversationId: from.conversationId,
    connectionId: null,
    tool,
    input,
    mission: null,
  });
  return id;
}
const answerOf = (page: Page, id: string) =>
  page.evaluate(
    (id) => ((window as any).workflowAnswers ?? []).find((a: any) => a.id === id),
    id,
  ) as Promise<{ text: string; error: boolean } | undefined>;
async function call(page: Page, from: Request, tool: string, input: unknown) {
  const id = await emitCall(page, from, tool, input);
  await expect.poll(() => answerOf(page, id)).toBeTruthy();
  return (await answerOf(page, id))!;
}
async function send(page: Page, text: string) {
  await page.getByLabel('Message', { exact: true }).fill(text);
  await page.getByRole('button', { name: 'Send message' }).click();
}
const notices = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-notices') ?? '[]') as any[]);
/** Waits until the sidebar counts this many chats waiting for you. */
const pending = (page: Page, count: number) =>
  expect(page.getByRole('status', { name: `${count} pending chats`, exact: true })).toHaveCount(1);
/** A chat at work whose agent starts a review, with the rows of both. */
async function withReview(page: Page, input: Record<string, unknown> = {}) {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await expect(page.getByLabel('Message', { exact: true })).toBeVisible();
  await send(page, 'Fix the login and have it reviewed.');
  const mine = await request(page, 0);
  const started = await call(page, mine, 'chat_start', {
    title: 'Review of the diff',
    message: 'Review the diff in C:\\game for bugs.',
    ...input,
  });
  expect(started.error).toBe(false);
  const review = await request(page, 1);
  const active = page.locator('#conversation-panel-active');
  const entry = active.locator('.conversation-entry').filter({ hasText: 'Fix the login' });
  return {
    mine,
    started,
    review,
    active,
    entry,
    row: entry.locator('.conversation-item'),
    sub: entry.locator('.subchat-item').filter({ hasText: 'Review of the diff' }),
  };
}

test('a chat an agent starts lies under its row, opens from its reply, and brings its reply back', async ({
  page,
}) => {
  const { mine, started, review, active, entry, row, sub } = await withReview(page);
  expect(started.text).toContain('It shows under this chat');
  // It got its task as its first message, and knows who reads its answer.
  expect(review.messages).toEqual([
    { role: 'user', text: 'Review the diff in C:\\game for bugs.' },
  ]);
  expect(review.agent.instructions).toContain("Another chat's agent started this chat");
  expect(review.conversationId).not.toBe(mine.conversationId);
  // One row for the two, the started one under it with what it uses and its running time.
  await expect(active.locator('.conversation-item')).toHaveCount(1);
  await expect(page.getByRole('tab', { name: /^Active/ })).toContainText('1');
  await expect(sub.locator('.chat-uses')).toHaveCount(1);
  await expect(sub.locator('.conversation-running')).toHaveText(/^\d+s$/);
  // The reply that started it shows it as a card, which opens it.
  const card = page.getByRole('list', { name: 'Started chats' }).getByRole('button');
  await expect(card).toHaveAccessibleName('Review of the diff, working');
  const wait = await emitCall(page, mine, 'chat_wait', {});
  await card.click();
  await expect(page.locator('.page-title')).toHaveText('Review of the diff');
  await expect(sub).toHaveAttribute('aria-current', 'page');
  // Its first message is the other chat's, not yours, and the way back is at its top.
  const task = page.getByTestId('message').first();
  await expect(task.getByRole('button', { name: /^Fix the login/ })).toBeVisible();
  await expect(task).toContainText('Review the diff in C:\\game for bugs.');
  await expect(task.getByRole('button', { name: 'Rewind here' })).toHaveCount(0);
  const banner = page.locator('.starter-banner');
  await expect(banner).toContainText('Sub-chat of Fix the login');
  // It is yours to write in as well.
  await expect(page.getByLabel('Message', { exact: true })).toBeVisible();
  expect(await answerOf(page, wait)).toBeUndefined();
  await banner.getByRole('button', { name: 'Open chat' }).click();
  await expect(row).toHaveAttribute('aria-current', 'page');
  // Its end answers the wait with all it wrote, and alerts nobody: it is the other chat's news.
  await reply(page, review.runId, 'Two bugs, both in `login.ts`.');
  await expect.poll(() => answerOf(page, wait)).toBeTruthy();
  const heard = (await answerOf(page, wait))!;
  expect(heard.error).toBe(false);
  expect(heard.text).toContain('The chat "Review of the diff"');
  expect(heard.text).toContain('has finished. Its reply:\n\nTwo bugs, both in `login.ts`.');
  await expect(card).toHaveAccessibleName('Review of the diff, finished');
  await expect(sub).toHaveClass(/idle/);
  await expect(entry.locator('.conversation-finished')).toHaveCount(0);
  await pending(page, 0);
  // The chat goes on with what it heard, and its own end is told once; nothing more wakes it.
  await reply(page, mine.runId, 'Fixed, with both bugs.');
  await pending(page, 1);
  await page.waitForTimeout(500);
  expect((await requests(page)).length).toBe(2);
  expect((await notices(page)).map((n) => n.conversationId)).not.toContain(review.conversationId);
});

test('a chat whose own reply ended goes on once the chat it started ends', async ({ page }) => {
  const { mine, review, row, sub } = await withReview(page);
  // Elsewhere on screen, so both would alert as they end.
  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  await reply(page, mine.runId, 'The review is on its way.');
  await expect(row.locator('.conversation-running')).toHaveCount(0);
  // It has not finished: no alert, no dot and no place in the count while the other works for it.
  await page.waitForTimeout(400);
  expect(await notices(page)).toEqual([]);
  await expect(row.locator('.conversation-finished')).toHaveCount(0);
  await pending(page, 0);
  // Nor does its row claim a monitor of its own.
  await expect(row.locator('.conversation-monitoring')).toHaveCount(0);
  await reply(page, review.runId, 'Two bugs.');
  // What it brought is the chat's next message, which its agent answers.
  const woken = await request(page, 2);
  expect(woken.conversationId).toBe(mine.conversationId);
  expect(woken.messages.at(-1)!.role).toBe('user');
  expect(woken.messages.at(-1)!.text).toContain('has finished. Its reply:\n\nTwo bugs.');
  await expect(row.locator('.conversation-running')).toBeVisible();
  await expect(sub.locator('.conversation-finished')).toHaveCount(0);
  expect(await notices(page)).toEqual([]);
  // It shows as a quiet line above the reply, which names the chat and opens it.
  await row.click();
  const line = page.getByTestId('ended-chats');
  await expect(line).toHaveText(/Review of the diff\s+finished/);
  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  // Now it finishes, and is told once.
  await reply(page, woken.runId, 'Both fixed.');
  await expect.poll(async () => (await notices(page)).length).toBe(1);
  expect((await notices(page))[0]).toMatchObject({
    conversationId: mine.conversationId,
    kind: 'complete',
    body: 'Both fixed.',
  });
  await expect(row.locator('.conversation-finished')).toBeVisible();
  await pending(page, 1);
});

test('a chat you rewound is left to you while the chat it started ends', async ({ page }) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await expect(page.getByLabel('Message', { exact: true })).toBeVisible();
  await send(page, 'Look at the login.');
  await reply(page, (await request(page, 0)).runId, 'It is fine.');
  await expect(page.getByTestId('message').last()).toHaveAttribute('data-status', 'complete');
  await send(page, 'Have it reviewed.');
  const mine = await request(page, 1);
  await call(page, mine, 'chat_start', { title: 'Review', message: 'Review the login.' });
  const review = await request(page, 2);
  await reply(page, mine.runId, 'It is on its way.');
  await expect(page.getByTestId('message').last()).toHaveAttribute('data-status', 'complete');
  await page.getByRole('button', { name: 'Rewind here' }).last().click();
  await expect(page.getByRole('button', { name: 'Undo rewind', exact: true })).toBeEnabled();
  // It would go on from its first reply, under the message you are changing.
  await reply(page, review.runId, 'Two bugs.');
  await page.waitForTimeout(500);
  expect(await requests(page)).toHaveLength(3);
  await expect(page.getByLabel('Message', { exact: true })).toHaveValue('Have it reviewed.');
  await expect(page.getByRole('button', { name: 'Undo rewind', exact: true })).toBeEnabled();
  // Your message goes first, and what the review brought follows its reply.
  await send(page, 'Have it reviewed by two.');
  await reply(page, (await request(page, 3)).runId, 'Done.');
  const woken = await request(page, 4);
  expect(woken.conversationId).toBe(mine.conversationId);
  expect(woken.messages.at(-1)!.text).toContain('Two bugs.');
});

test('what a started chat asks you reaches you, and what you write in it is yours', async ({
  page,
}) => {
  const { mine, review, row, sub, entry } = await withReview(page);
  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  await ask(page, review.runId);
  await expect.poll(async () => (await notices(page)).map((n) => n.kind)).toEqual(['attention']);
  expect((await notices(page))[0]).toMatchObject({
    conversationId: review.conversationId,
    title: 'Review of the diff',
  });
  await expect(sub.locator('.conversation-waiting')).toBeVisible();
  await pending(page, 1);
  // Folded away, its question still shows on the row above.
  const fold = entry.getByRole('button', { name: /: sub-chats$/ });
  await fold.click();
  await expect(sub).toHaveCount(0);
  await expect(row.locator('.conversation-waiting')).toBeVisible();
  await expect(row).toHaveAccessibleName(/Review of the diff waits for you/);
  await fold.click();
  await reply(page, review.runId, 'Two bugs.');
  await pending(page, 0);
  // A reply to you ends as any chat's does, and wakes nobody once its starter ended too.
  await sub.click();
  await send(page, 'And the tests?');
  const mineToo = await request(page, 2);
  expect(mineToo.conversationId).toBe(review.conversationId);
  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  await reply(page, mineToo.runId, 'They pass.');
  await expect
    .poll(async () => (await notices(page)).map((n) => n.kind))
    .toEqual(['attention', 'complete']);
  await expect(sub.locator('.conversation-finished')).toBeVisible();
  await pending(page, 1);
  await sub.click();
  await expect(sub.locator('.conversation-finished')).toHaveCount(0);
  // The chat that started it hears of it once, as its own reply ends.
  await reply(page, mine.runId, 'On it.');
  const woken = await request(page, 3);
  expect(woken.conversationId).toBe(mine.conversationId);
});

test('a chat and those it started go to History and are deleted together', async ({ page }) => {
  const { mine, review, active, entry, row, sub } = await withReview(page);
  const wait = await emitCall(page, mine, 'chat_wait', {});
  await reply(page, review.runId, 'Two bugs.');
  await expect.poll(() => answerOf(page, wait)).toBeTruthy();
  const asset = await call(page, mine, 'chat_start', { title: 'Icon', message: 'Draw it.' });
  expect(asset.error).toBe(false);
  const icon = await request(page, 2);
  await reply(page, mine.runId, 'Done.');
  // While one of them works, the chat stays.
  await row.hover();
  await expect(entry.getByRole('button', { name: /^Move Fix the login/ })).toHaveCount(0);
  await reply(page, icon.runId, 'Drawn.', 'cancelled');
  // One you stopped wakes nobody.
  await page.waitForTimeout(300);
  expect((await requests(page)).length).toBe(3);
  // One put away by itself stays under its chat, behind a row of its own.
  await sub.hover();
  await entry.getByRole('button', { name: 'Move Review of the diff to history' }).click();
  await expect(sub).toHaveCount(0);
  const more = entry.getByRole('button', { name: '1 in History' });
  await more.click();
  await expect(sub).toBeVisible();
  await expect(more).toHaveCount(0);
  await expect(active.locator('.conversation-item')).toHaveCount(1);
  // The chat takes both along, where they start folded under its row.
  await row.hover();
  await entry.getByRole('button', { name: /^Move Fix the login/ }).click();
  await expect(active.locator('.conversation-item')).toHaveCount(0);
  await page.getByRole('tab', { name: /^History/ }).click();
  const history = page.locator('#conversation-panel-history');
  await expect(history.locator('.conversation-item')).toHaveCount(1);
  await expect(history.locator('.subchat-item')).toHaveCount(0);
  await history.getByRole('button', { name: /: sub-chats$/ }).click();
  await expect(history.locator('.subchat-item')).toHaveText([/^Review of the diff/, /^Icon/]);
  // Deleting the chat names them, and takes them too.
  await history.locator('.conversation-item').click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Delete conversation' }).click();
  const dialog = page.getByRole('alertdialog');
  await expect(dialog).toContainText('Its 2 sub-chats go with it.');
  await dialog.getByRole('button', { name: 'Delete conversation' }).click();
  await expect(dialog).toHaveCount(0);
  await expect(history.locator('.conversation-item, .subchat-item')).toHaveCount(0);
});

test('one sub-chat is deleted by itself, and a search finds one by its own name', async ({
  page,
}) => {
  const { mine, review, active, entry, sub } = await withReview(page);
  await reply(page, review.runId, 'Two bugs.');
  const search = page.getByRole('textbox', { name: 'Search conversations' });
  await search.fill('review of');
  // Its chat does not match, so it has a row of its own.
  await expect(active.locator('.conversation-item')).toHaveText([/^Review of the diff/]);
  await search.fill('');
  await expect(sub).toBeVisible();
  await sub.click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Delete conversation' }).click();
  await page.getByRole('alertdialog').getByRole('button', { name: 'Delete conversation' }).click();
  await expect(sub).toHaveCount(0);
  await expect(entry).toBeVisible();
  // What it started stays with the chat that started it, and reads as gone.
  const read = await call(page, mine, 'chat_read', {});
  expect(read.text).toContain('This chat started no other chat');
});

test('a chat started apart stands among yours, and Off gives each a row of its own', async ({
  page,
}) => {
  const { mine, review, active, sub } = await withReview(page, { separate: true });
  await expect(sub).toHaveCount(0);
  await expect(active.locator('.conversation-item')).toHaveCount(2);
  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  // Its end is told as any chat's, and wakes nobody.
  await reply(page, review.runId, 'Two bugs.');
  await expect
    .poll(async () => (await notices(page)).map((n) => n.conversationId))
    .toEqual([review.conversationId]);
  await reply(page, mine.runId, 'Done.');
  await pending(page, 2);
  expect((await requests(page)).length).toBe(2);
  // A sub-chat, with nothing listed under rows.
  await active.locator('.conversation-item').filter({ hasText: 'Fix the login' }).click();
  await send(page, 'Again.');
  const again = await request(page, 2);
  await call(page, again, 'chat_start', { title: 'Icon', message: 'Draw it.' });
  await request(page, 3);
  await expect(active.locator('.subchat-item')).toHaveText([/^Icon/]);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('radiogroup', { name: 'Sub-chats', exact: true })
    .getByRole('radio', { name: 'Off', exact: true })
    .click();
  await expect(active.locator('.subchat-item')).toHaveCount(0);
  await expect(active.locator('.conversation-item').filter({ hasText: 'Icon' })).toBeVisible();
});

test('a reloaded window goes on holding what a chat waits for', async ({ page }) => {
  const { mine, review, sub } = await withReview(page);
  const wait = await emitCall(page, mine, 'chat_wait', { chats: [review.conversationId] });
  // The app keeps the call, and the window before it went without answering.
  const held = {
    id: wait,
    runId: mine.runId,
    conversationId: mine.conversationId,
    connectionId: null,
    tool: 'chat_wait',
    input: { chats: [review.conversationId] },
    mission: null,
  };
  const saved = () =>
    page.evaluate(() => JSON.parse(localStorage.getItem('test-workspace') ?? 'null'));
  await expect
    .poll(async () => (await saved())?.conversations.map((c: any) => c.messages.at(-1)?.runId))
    .toEqual([review.runId, mine.runId]);
  const runs = [mine, review].map((r) => ({
    runId: r.runId,
    conversationId: r.conversationId,
    events: [{ kind: 'activity', text: 'Connected' }],
  }));
  await page.evaluate((runs) => {
    const session = JSON.parse(localStorage.getItem('test-workspace')!).appSessions.at(-1);
    localStorage.setItem(
      'test-app-session',
      JSON.stringify({ id: session.id, startedAt: Date.parse(session.startedAt), reloaded: true }),
    );
    localStorage.setItem('test-live-runs', JSON.stringify(runs));
  }, runs);
  await page.addInitScript((call) => ((window as any).pendingWorkflowCalls = [call]), held);
  await page.reload();
  await expect(sub.locator('.conversation-running')).toBeVisible();
  await page.waitForTimeout(300);
  expect(await answerOf(page, wait)).toBeUndefined();
  await page.evaluate((runId) => {
    (window as any).emitFollowed(runId, { kind: 'text', text: 'Two bugs.' });
    (window as any).endFollowed(runId, 'complete');
  }, review.runId);
  await expect.poll(() => answerOf(page, wait)).toBeTruthy();
  expect((await answerOf(page, wait))!.text).toContain('Two bugs.');
});
