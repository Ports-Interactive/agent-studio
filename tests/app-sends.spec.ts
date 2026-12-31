import { test, expect, type Page } from '@playwright/test';
import { called, desktop, loading, openChat } from './app-helper';
import { installation } from './large-workspace';

// A desktop whose app starts the replies of its chats itself (src-tauri/core/src/sends.rs,
// docs/decisions/one-core.md): the window asks it to send, shows the message at once and follows
// the reply by its run, and leaves it the queue, the chats a usage limit stopped and the idle ones.
// The window hears of the replies the app begins by itself, takes their chats as the app saved them
// and follows them too.
const composer = (page: Page) => page.getByLabel('Message', { exact: true });
const queue = (page: Page) => page.getByRole('list', { name: 'Queued messages' });
async function send(page: Page, text: string) {
  await composer(page).fill(text);
  await composer(page).press('Enter');
}
/** The messages of a chat in this window's changes, whole or put, by id. */
async function carried(page: Page, chat: string) {
  const changes = (await called(page, 'change_workspace')) as any[];
  return changes
    .flatMap((asked) => asked.changes ?? [])
    .filter((change) => change.id === chat)
    .flatMap((change) => [...(change.put ?? []), ...(change.whole?.messages ?? [])])
    .map((message) => message.id as string);
}

test('the composer asks the app to send and follows the reply it starts', async ({ page }) => {
  const workspace = await desktop(page);
  await page.goto('/');
  const chat = workspace.conversations[1];
  await openChat(page, chat);
  // The app answers a moment later: the message shows meanwhile, and no change carries it.
  await page.evaluate(() => {
    const w = window as any;
    w.answerSends = new Promise((resolve) => (w.answer = resolve));
  });
  await send(page, 'Run the tests');
  await expect.poll(async () => (await called(page, 'send_message')).length).toBe(1);
  await expect(page.getByText('Run the tests', { exact: true })).toBeVisible();
  const [{ ask }] = await called(page, 'send_message');
  expect(ask).toMatchObject({ conversationId: chat.id, modelName: 'Opus' });
  expect(ask.message.blocks).toEqual([{ type: 'markdown', text: 'Run the tests' }]);
  const ids = await carried(page, chat.id);
  expect(ids).not.toContain(ask.message.id);
  expect(ids).not.toContain(ask.replyId);
  // The chat's own change went before it: it is back in Active.
  const changes = (await called(page, 'change_workspace')) as any[];
  const heads = changes
    .flatMap((asked) => asked.changes ?? [])
    .filter((change) => change.id === chat.id)
    .map((change) => change.head ?? change.whole);
  expect(heads.at(-1)?.archived).toBe(false);
  await page.evaluate(() => (window as any).answer());
  await expect.poll(async () => (await called(page, 'follow_run')).length).toBe(1);
  expect((await called(page, 'follow_run'))[0].runId).toBe(ask.runId);
  await page.evaluate((run) => {
    const { app } = window as any;
    app.reports(run, { kind: 'text', text: 'All of them pass.' });
  }, ask.runId);
  await expect(page.getByText('All of them pass.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();
  await page.evaluate((run) => (window as any).app.ends(run), ask.runId);
  await expect(page.getByRole('button', { name: 'Send message', exact: true })).toBeVisible();
  // The window never made a request of its own.
  expect(await called(page, 'run_agent')).toEqual([]);
});

test('a chat an agent starts and the wake of its starter go through the app, the wake once it can', async ({
  page,
}) => {
  test.slow();
  const workspace = await desktop(page);
  await page.goto('/');
  const chat = workspace.conversations[1];
  await openChat(page, chat);
  await send(page, 'Have it reviewed');
  await expect.poll(async () => (await called(page, 'send_message')).length).toBe(1);
  const asks = async () => (await called(page, 'send_message')).map((args) => args.ask);
  const [mine] = await asks();
  const id = crypto.randomUUID();
  await page.evaluate((call) => (window as any).app.calls(call), {
    id,
    runId: mine.runId,
    conversationId: chat.id,
    connectionId: null,
    tool: 'chat_start',
    input: { title: 'Review', message: 'Review the diff.' },
    mission: null,
  });
  // The app holds the new chat, with its starter, before it is asked to send in it.
  await expect.poll(async () => (await asks()).length).toBe(2);
  const review = (await asks())[1];
  expect(review).toMatchObject({
    conversationId: id,
    message: { senders: [{ chatId: chat.id, name: chat.title }] },
  });
  const held = (id: string) =>
    page.evaluate((id) => (window as any).store.chats.get(id) as any, id);
  expect((await held(id)).startedBy).toEqual({ chatId: chat.id, runId: mine.runId });
  const end = (runId: string, text: string) =>
    page.evaluate(
      ({ runId, text }) => {
        const { app } = window as any;
        app.reports(runId, { kind: 'text', text });
        app.ends(runId);
      },
      { runId, text },
    );
  await end(mine.runId, 'It is on its way.');
  await expect(page.getByRole('button', { name: 'Send message', exact: true })).toBeVisible();
  // Another reply of the starter begins in the app first: nothing of the wake stays in the chat.
  await page.evaluate(() => ((window as any).busy = true));
  await end(review.runId, 'Two bugs.');
  await expect.poll(async () => (await asks()).length).toBe(3);
  expect((await asks())[2].conversationId).toBe(chat.id);
  await expect(page.getByTestId('ended-chats')).toHaveCount(0);
  await expect(page.getByText('This conversation is already responding')).toHaveCount(0);
  await expect(queue(page)).toHaveCount(0);
  await expect(page.getByTestId('message').last()).toContainText('It is on its way.');
  // It goes once it can, with all it brought.
  await page.evaluate(() => ((window as any).busy = false));
  await expect.poll(async () => (await asks()).length, { timeout: 25_000 }).toBe(4);
  const woken = (await asks())[3];
  expect(woken.conversationId).toBe(chat.id);
  expect(woken.message.senders).toEqual([{ chatId: id, name: 'Review', result: 'complete' }]);
  expect(woken.message.blocks[0].text).toContain('has finished. Its reply:\n\nTwo bugs.');
  await expect(page.getByTestId('ended-chats')).toHaveText(/Review\s+finished/);
  expect(await called(page, 'run_agent')).toEqual([]);
});

test('the app sends what waits in a chat’s queue, and the window follows it', async ({ page }) => {
  const workspace = await desktop(page);
  await page.goto('/');
  const chat = workspace.conversations[1];
  await openChat(page, chat);
  await send(page, 'Run the tests');
  await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();
  await send(page, 'Then document it');
  await expect(queue(page).getByText('Then document it')).toBeVisible();
  // The app holds the queue before the reply ends.
  await expect
    .poll(() => page.evaluate(() => (window as any).store.index.queuedMessages?.length ?? 0))
    .toBe(1);
  await page.evaluate(() => {
    const w = window as any;
    w.app.reports(w.run, { kind: 'text', text: 'All of them pass.' });
    w.app.ends(w.run);
  });
  // The window sends nothing by itself once the reply ended.
  await page.waitForTimeout(1_000);
  expect(await called(page, 'send_message')).toHaveLength(1);
  await expect(queue(page).getByText('Then document it')).toBeVisible();
  const run = await page.evaluate((id) => (window as any).app.sendsQueued(id), chat.id);
  await expect(queue(page)).toHaveCount(0);
  await expect(page.getByText('Then document it', { exact: true })).toBeVisible();
  await expect.poll(async () => (await called(page, 'follow_run')).at(-1)?.runId).toBe(run);
  await page.evaluate((run) => {
    (window as any).app.reports(run, { kind: 'text', text: 'It is documented.' });
  }, run);
  await expect(page.getByText('It is documented.')).toBeVisible();
  await page.evaluate((run) => (window as any).app.ends(run), run);
  await expect(page.getByRole('button', { name: 'Send message', exact: true })).toBeVisible();
  expect(await called(page, 'run_agent')).toEqual([]);
  expect(await called(page, 'send_message')).toHaveLength(1);
});

test('a queued message carries the model chosen for it, whatever the app has of its chat', async ({
  page,
}) => {
  const workspace = await desktop(page);
  await page.goto('/');
  const chat = workspace.conversations[1];
  await openChat(page, chat);
  await send(page, 'Run the tests');
  await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();
  await send(page, 'Then document it');
  await page.getByRole('combobox', { name: 'Model', exact: true }).click();
  await page.getByRole('option', { name: 'CLI default' }).click();
  await send(page, 'And ship it');
  const saved = () =>
    page.evaluate((id) => {
      const { chats, index } = (window as any).store;
      const { settings, chosenAt } = chats.get(id);
      const waiting = (index.queuedMessages ?? []).map((m: any) => [m.settings.model, m.chosenAt]);
      return { chat: [settings.model, chosenAt], waiting };
    }, chat.id);
  await expect.poll(async () => (await saved()).chat[0]).toBe('');
  const now = await saved();
  expect(now.chat[1]).toMatch(/^20/);
  expect(now.waiting).toEqual([['opus', undefined], now.chat]);
});

test('the next reply may begin before the window hears that the last one ended', async ({
  page,
}) => {
  const workspace = await desktop(page);
  await page.goto('/');
  const chat = workspace.conversations[1];
  await openChat(page, chat);
  await send(page, 'Run the tests');
  await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();
  await send(page, 'Then document it');
  await expect
    .poll(() => page.evaluate(() => (window as any).store.index.queuedMessages?.length ?? 0))
    .toBe(1);
  const first = await page.evaluate(() => (window as any).run as string);
  const next = await page.evaluate((id) => {
    const w = window as any;
    w.app.reports(w.run, { kind: 'text', text: 'All of them pass.' });
    w.app.ends(w.run, 'complete', false);
    const next = w.app.sendsQueued(id);
    w.app.reports(next, { kind: 'text', text: 'It is documented.' });
    return next;
  }, chat.id);
  await expect(page.getByText('It is documented.')).toBeVisible();
  await page.evaluate(() => (window as any).hear());
  // The end of the first one ends nothing of the second, and is saved as it is.
  await page.waitForTimeout(1_000);
  await expect(page.getByText('All of them pass.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();
  await page.evaluate((run) => (window as any).app.ends(run), next);
  await expect(page.getByRole('button', { name: 'Send message', exact: true })).toBeVisible();
  const ended = () =>
    page.evaluate(
      ({ id, ours }) =>
        (window as any).store.chats
          .get(id)
          .messages.filter((m: any) => ours.includes(m.runId))
          .map((m: any) => [m.runId, m.status]),
      { id: chat.id, ours: [first, next] },
    );
  await expect.poll(ended).toEqual([
    [first, 'complete'],
    [next, 'complete'],
  ]);
});

test('a message held behind a stopped reply comes back to the composer', async ({ page }) => {
  const workspace = await desktop(page);
  await page.goto('/');
  const chat = workspace.conversations[1];
  await openChat(page, chat);
  await send(page, 'Run the tests');
  await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();
  await send(page, 'Then document it');
  await expect
    .poll(() => page.evaluate(() => (window as any).store.index.queuedMessages?.length ?? 0))
    .toBe(1);
  await page.getByRole('button', { name: 'Stop response' }).click();
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);
  await page.evaluate((id) => (window as any).app.holds(id), chat.id);
  await expect(composer(page)).toHaveValue('Then document it');
  await expect(queue(page)).toHaveCount(0);
  expect(await called(page, 'send_message')).toHaveLength(1);
});

test('a message the app finds its chat busy for waits in the queue', async ({ page }) => {
  const workspace = await desktop(page);
  await page.goto('/');
  const chat = workspace.conversations[1];
  await openChat(page, chat);
  // The chat's CLI began a turn by itself that this window has not heard of.
  await page.evaluate(() => ((window as any).busy = true));
  await send(page, 'Run the tests');
  await expect(queue(page).getByText('Run the tests')).toBeVisible();
  await expect(composer(page)).toHaveValue('');
  const [{ ask }] = await called(page, 'send_message');
  await expect
    .poll(() =>
      page.evaluate(
        () => (window as any).store.index.queuedMessages?.map((m: any) => m.text) ?? [],
      ),
    )
    .toEqual(['Run the tests']);
  // Nothing of it reached the chat.
  const ids = await carried(page, chat.id);
  expect(ids).not.toContain(ask.message.id);
  expect(ids).not.toContain(ask.replyId);
  expect(await called(page, 'follow_run')).toEqual([]);
});

test('a queued message is taken back only while the app holds it', async ({ page }) => {
  const workspace = await desktop(page);
  await page.goto('/');
  const chat = workspace.conversations[1];
  await openChat(page, chat);
  await send(page, 'Run the tests');
  await send(page, 'First');
  await send(page, 'Second');
  await expect(queue(page).getByRole('listitem')).toHaveCount(2);
  const back = queue(page)
    .getByRole('listitem')
    .filter({ hasText: 'First' })
    .getByRole('button', { name: 'Return queued message to the composer' });
  await back.click();
  await expect(composer(page)).toHaveValue('First');
  await expect(queue(page).getByRole('listitem')).toHaveCount(1);
  await composer(page).fill('');
  // The app sends the other one just before it is taken back, which the window has yet to hear.
  await page.evaluate((id) => {
    const w = window as any;
    w.app.ends(w.run);
    w.app.sendsQueued(id, false);
  }, chat.id);
  await queue(page).getByRole('button', { name: 'Return queued message to the composer' }).click();
  await expect.poll(async () => (await called(page, 'hold_queued')).length).toBe(2);
  await page.waitForTimeout(500);
  await expect(composer(page)).toHaveValue('');
});

test('a window that starts while the app begins a reply follows it', async ({ page }) => {
  const queued = {
    id: 'c1000000-0000-4000-8000-000000000001',
    text: 'Then document it',
    from: installation.id,
    at: '2026-12-20T14:00:00.000Z',
  };
  const workspace = await desktop(page, (workspace) => {
    workspace.queuedMessages = [{ ...queued, conversationId: workspace.conversations[1].id }];
  });
  const chat = workspace.conversations[1];
  await page.addInitScript((id) => {
    const w = window as any;
    // After the window listed the replies under way, and before it read this chat.
    w.whileReading = () => {
      w.whileReading = undefined;
      w.began = w.app?.sendsQueued(id, false);
    };
  }, chat.id);
  await page.goto('/');
  const began = () => page.evaluate(() => (window as any).began as string);
  await expect.poll(began, loading).toBeTruthy();
  const run = await began();
  await expect
    .poll(async () => (await called(page, 'follow_run')).map((args) => args.runId), loading)
    .toContain(run);
  // It is no reply the app's last stop interrupted: it runs on, in a chat that stays open.
  expect((await called(page, 'cancel_run')).map((args) => args.runId)).not.toContain(run);
  await page.evaluate((run) => {
    (window as any).app.reports(run, { kind: 'text', text: 'It is documented.' });
  }, run);
  await page.getByRole('tab', { name: /^Active/ }).click();
  await page
    .locator('.conversation-item')
    .filter({ has: page.getByText(chat.title, { exact: true }) })
    .click(loading);
  await expect(page.getByText('It is documented.')).toBeVisible();
  // The app goes on with chats by itself once the window said which ones workflows drive, after
  // what its start changed was saved.
  const order = await page.evaluate(() =>
    (window as any).calls
      .map((call: any) => call.command)
      .filter((command: string) => ['change_workspace', 'workflow_chats'].includes(command)),
  );
  expect(order.indexOf('workflow_chats')).toBeGreaterThan(order.indexOf('change_workspace'));
  expect((await called(page, 'workflow_chats'))[0].chats).toEqual({
    chats: [],
    missions: {},
    assistants: [],
  });
});

test('Stop pressed as a message goes out ends the reply the app starts', async ({ page }) => {
  const workspace = await desktop(page);
  await page.goto('/');
  await openChat(page, workspace.conversations[1]);
  await page.evaluate(() => {
    const w = window as any;
    w.answerSends = new Promise((resolve) => (w.answer = resolve));
  });
  await send(page, 'Run the tests');
  await expect.poll(async () => (await called(page, 'send_message')).length).toBe(1);
  const stop = page.getByRole('button', { name: 'Stop response' });
  await expect(stop).toBeEnabled();
  await page.waitForTimeout(600);
  await stop.click();
  await page.evaluate(() => (window as any).answer());
  await expect(page.getByRole('button', { name: 'Send message', exact: true })).toBeVisible();
  const [{ ask }] = await called(page, 'send_message');
  const saved = await page.evaluate(
    ({ chat, reply }) =>
      (window as any).store.chats.get(chat).messages.find((m: any) => m.id === reply)?.status,
    { chat: ask.conversationId, reply: ask.replyId },
  );
  expect(saved).toBe('cancelled');
});
