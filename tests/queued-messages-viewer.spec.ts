import { test, expect, type Page, type Route } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { goesWith } from '../src/lib/queue';
import { emptyShared } from '../src/lib/sync';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { signInPwa } from './pwa-helper';

// A message queued behind a running reply is the workspace's, not the window's (requested
// 2026-12-06, after one queued from the phone showed nowhere else): every device lists a chat's
// queue, and the computer running the chat sends its next message when the reply ends, whichever
// device queued it. A message held after a stopped reply goes back to the device that wrote it.

const desktopId = '11111111-1111-4111-8111-111111111111';
const runCount = (page: Page) =>
  page.evaluate(() => Number(localStorage.getItem('test-run-count') ?? 0));
const lastUserText = (page: Page) =>
  page.evaluate(
    () =>
      JSON.parse(localStorage.getItem('test-last-request') ?? '{}').messages?.at(-1)?.text as
        string | undefined,
  );
const finishReply = (page: Page, text: string) =>
  page.evaluate((text) => {
    (window as any).emitCapability({ kind: 'text', text });
    (window as any).finishCapabilities('complete');
  }, text);

test('the phone and the desktop share a chat’s queue, and the desktop sends it', async ({
  page,
  browser,
}, testInfo) => {
  test.setTimeout(120_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-queued-viewer-'));
  const token = 'synthetic-queued-messages-relay-key';
  const relay = createRelay({ token, directory, webDirectory: resolve('build') });
  await new Promise<void>((done) => relay.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(relay.address() as { port: number }).port}`;
  const call = async (method: string, path: string, body?: unknown) => {
    const response = await fetch(`${url}/${path}`, {
      method,
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': desktopId,
        'content-type': 'application/json',
      },
      body: body == null ? undefined : JSON.stringify(body),
    });
    return { status: response.status, body: await response.json() };
  };
  const relayQueue = async () =>
    ((await call('GET', 'v1/state')).body.workspace.queuedMessages ?? []).map(
      (m: { text: string; held?: true }) => `${m.text}${m.held ? ' (held)' : ''}`,
    );
  const phoneContext = await browser.newContext({
    viewport: { width: 390, height: 844 },
    isMobile: true,
    hasTouch: true,
  });
  try {
    // This computer runs the chat and syncs it through the relay.
    await page.exposeFunction('relayBridge', (method: string, path: string, body?: unknown) =>
      call(method, path, body),
    );
    await mockDesktop(page, 'capabilities');
    await page.addInitScript((url) => {
      const w = window as any,
        native = w.__TAURI_INTERNALS__,
        invoke = native.invoke;
      let sync: unknown = null;
      native.invoke = async (command: string, args: any) => {
        args = w.studioCallArguments(command, args);
        if (command === 'relay_resume') return url;
        if (command === 'relay_request') return w.relayBridge(args.method, args.path, args.body);
        if (command === 'open_sync_state') return { whole: sync };
        if (command === 'save_sync_state') {
          sync = w.studioCheckpoint(sync, args);
          return;
        }
        return invoke(command, args);
      };
    }, url);
    await page.goto('/');
    await chooseTestFolder(page);
    const input = page.getByLabel('Message', { exact: true });
    await input.fill('Build the importer');
    await page.getByRole('button', { name: 'Send message', exact: true }).click();
    const stop = page.getByRole('button', { name: 'Stop response' });
    await expect(stop).toBeVisible();
    await expect
      .poll(
        async () =>
          (await call('GET', 'v1/state')).body.workspace.conversations.some(
            (c: { messages: { status: string }[] }) => c.messages.at(-1)?.status === 'running',
          ),
        { timeout: 15_000 },
      )
      .toBe(true);

    // The phone opens the chat while its reply runs and queues a message behind it.
    const phone = await phoneContext.newPage();
    await phone.goto(url);
    await signInPwa(phone, token);
    // Its row says more than its title once the phone heard that its reply ended elsewhere.
    const openChat = async () => {
      await phone.getByRole('button', { name: 'Open conversations', exact: true }).click();
      await phone.getByRole('button', { name: /^Build the importer(,|$)/ }).click();
    };
    await openChat();
    await expect(phone.getByRole('button', { name: 'Stop response' })).toBeVisible({
      timeout: 15_000,
    });
    const phoneInput = phone.getByLabel('Message', { exact: true });
    await phoneInput.fill('Then add tests');
    await phone.getByRole('button', { name: 'Queue message' }).click();
    const phoneQueue = phone.getByRole('list', { name: 'Queued messages' });
    await expect(phoneQueue.getByText('Then add tests')).toBeVisible();
    await expect(phoneQueue.getByText('After this reply')).toBeVisible();
    await expect(phoneInput).toHaveValue('');
    await phone.screenshot({ path: testInfo.outputPath('phone-queue.png') });

    // The desktop shows it, and sends it once the reply completes.
    const queue = page.getByRole('list', { name: 'Queued messages' });
    await expect(queue.getByText('Then add tests')).toBeVisible({ timeout: 15_000 });
    await expect(queue.getByText('After this reply')).toBeVisible();
    expect(await runCount(page)).toBe(1);
    await finishReply(page, 'Importer built.');
    await expect.poll(() => runCount(page)).toBe(2);
    expect(await lastUserText(page)).toBe('Then add tests');
    await expect(queue).toHaveCount(0);
    await expect.poll(relayQueue, { timeout: 15_000 }).toEqual([]);
    // The phone sees it sent, and sends nothing itself.
    await expect(phoneQueue).toHaveCount(0, { timeout: 15_000 });
    await expect(phone.locator('.message.user').getByText('Then add tests')).toBeVisible({
      timeout: 15_000,
    });

    // A message the desktop queues shows on the phone.
    await expect(stop).toBeVisible();
    await input.fill('And document it');
    await page.getByRole('button', { name: 'Queue message' }).click();
    await expect(queue.getByText('And document it')).toBeVisible();
    await expect(phoneQueue.getByText('And document it')).toBeVisible({ timeout: 15_000 });

    // The phone queues another one and leaves the chat; the desktop then stops the reply.
    await phoneInput.fill('One more from the phone');
    await phone.getByRole('button', { name: 'Queue message' }).click();
    await expect(phoneQueue.getByRole('listitem')).toHaveCount(2);
    await expect(queue.getByText('One more from the phone')).toBeVisible({ timeout: 15_000 });
    await phone.getByRole('button', { name: 'Open conversations', exact: true }).click();
    await phone.getByRole('button', { name: 'New conversation', exact: true }).first().click();
    await stop.click();
    // Nothing goes after a stopped reply: the desktop's own message returns to its composer,
    // and the phone's waits for the phone, marked as not sent.
    await expect(input).toHaveValue('And document it');
    await expect(queue.getByRole('listitem')).toHaveCount(1);
    await expect(queue.getByText('One more from the phone')).toBeVisible();
    await expect(queue.getByText('Not sent')).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath('desktop-held.png') });
    await expect.poll(relayQueue, { timeout: 15_000 }).toEqual(['One more from the phone (held)']);

    // Back in the chat, the phone takes it back into its composer, and it leaves every list. What
    // returned to the desktop's is a draft, which both show (requested 2026-12-10).
    await openChat();
    await expect(phoneInput).toHaveValue(/One more from the phone/, { timeout: 15_000 });
    await expect(phoneInput).toHaveValue(/And document it/, { timeout: 15_000 });
    await expect(input).toHaveValue(await phoneInput.inputValue(), { timeout: 15_000 });
    await expect(phoneQueue).toHaveCount(0);
    await expect(queue).toHaveCount(0, { timeout: 15_000 });
    await expect.poll(relayQueue, { timeout: 15_000 }).toEqual([]);
    expect(await runCount(page)).toBe(2);
  } finally {
    await phoneContext.close();
    relay.closeAllConnections();
    await new Promise<void>((done) => relay.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});

// The computer that runs a chat answers a queued message with what the relay has by then. The Viewer
// reads a chat and then its own settings as it syncs, so a message queued in between, right after its
// chat got another model, comes there before that, and ran with the one from before (2026-12-29).
test('a message goes with the model chosen for it, whatever the Viewer’s sync was at', async ({
  page,
}) => {
  test.setTimeout(120_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-queued-model-'));
  const token = 'synthetic-queued-model-relay-key';
  // An answer holds one chat.
  const relay = createRelay({
    token,
    directory,
    webDirectory: resolve('build'),
    limits: { answer: 1 },
  });
  await new Promise<void>((done) => relay.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(relay.address() as { port: number }).port}`;
  const [computer, account, connection, asked, other] = Array.from({ length: 5 }, () =>
    crypto.randomUUID(),
  );
  const ask = (method: string, path: string, body?: unknown) =>
    fetch(`${url}/v1/${path}`, {
      method,
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': computer,
        'content-type': 'application/json',
      },
      body: body == null ? undefined : JSON.stringify(body),
    });
  const call = async (method: string, path: string, body?: unknown) => {
    const response = await ask(method, path, body);
    expect(response.ok, path).toBe(true);
    return (await response.json()) as any;
  };
  const words = (text: string) => [{ type: 'markdown' as const, text }];
  const at = new Date().toISOString();
  const shared = emptyShared();
  shared.fleet.computers.push({ id: computer, name: 'Desktop' });
  shared.fleet.environments.push({
    id: computer,
    computerId: computer,
    name: 'Windows',
    platform: 'windows',
  });
  shared.fleet.accounts.push({ id: account, name: 'Codex', provider: 'codex', purpose: 'work' });
  shared.fleet.connections.push({
    id: connection,
    accountId: account,
    environmentId: computer,
    profile: 'existing',
  });
  const settings = {
    provider: 'codex' as const,
    model: 'one',
    reasoning: '' as const,
    instructions: '',
    connectionId: connection,
  };
  type Chat = (typeof shared.conversations)[number];
  const chat = (id: string, title: string, status: 'running' | 'complete'): Chat => ({
    id,
    title,
    settings,
    createdAt: at,
    updatedAt: at,
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'user',
        blocks: words('Go'),
        status: 'complete',
        createdAt: at,
      },
      {
        id: crypto.randomUUID(),
        role: 'assistant',
        runId: crypto.randomUUID(),
        settings,
        blocks: words('Step 1'),
        status,
        createdAt: at,
      },
    ],
  });
  const [importer, docs] = [
    chat(asked, 'Build the importer', 'running'),
    chat(other, 'Write the docs', 'complete'),
  ];
  shared.conversations.push(importer, docs);
  // The computer runs the first one's reply, says that it is there and names its models.
  const work = async () => {
    await call('POST', 'heartbeat', {
      environmentId: computer,
      connections: [
        {
          connectionId: connection,
          installed: true,
          auth: 'ready',
          detail: 'Synthetic executor',
          version: 'test',
        },
      ],
      running: [importer.messages[1].runId],
      queues: true,
    });
    const model = (id: string, name: string) => ({
      id,
      name,
      reasoningLevels: [],
      defaultReasoning: '',
    });
    const codex = [model('one', 'Model One'), model('two', 'Model Two')];
    for (const job of await call('GET', 'jobs'))
      await call('PUT', `jobs/${job.id}`, {
        status: job.method === 'models' ? 'complete' : 'error',
        events: [],
        ...(job.method === 'models' ? { result: { codex, claude: [] } } : { error: 'Not here.' }),
      });
  };
  const onRelay = async (id: string) =>
    (await call('POST', 'state/chats', { ids: [id] })).chats[0] as Chat;
  // What the reply says there, written again where the Viewer wrote first.
  const writes = async (id: string, text: string) => {
    for (;;) {
      const { revision } = await call('GET', 'state/revision');
      const now = await onRelay(id);
      now.messages[1].blocks = words(text);
      if ((await ask('POST', 'state/patch', { revision, upsert: [now] })).ok) return;
    }
  };
  let working: ReturnType<typeof setInterval> | undefined;
  try {
    await call('PUT', 'state', { revision: 0, workspace: shared });
    await work();
    working = setInterval(() => void work().catch(() => {}), 300);
    // The models each queued message would go with, from when the relay has it.
    const models: Record<string, Set<unknown>> = {};
    let copy = importer;
    let waiting: NonNullable<typeof shared.queuedMessages> = [];
    page.on('response', (response) => {
      if (!response.url().endsWith('/v1/state/patch') || !response.ok()) return;
      const { upsert = [], meta } = response.request().postDataJSON();
      copy = upsert.find((c: Chat) => c.id === asked) ?? copy;
      waiting = meta?.queuedMessages ?? waiting;
      for (const message of waiting)
        (models[message.text] ??= new Set()).add(goesWith(message, copy).model);
    });
    const goes = (text: string) => [...(models[text] ?? [])];
    await page.goto(url);
    await signInPwa(page, token);
    await page.getByRole('button', { name: /^Build the importer(,|$)/ }).click();
    await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();
    const queue = page.getByRole('list', { name: 'Queued messages' });
    const queues = async (name: string, text: string) => {
      await page.getByRole('combobox', { name: 'Model', exact: true }).click();
      await page.getByRole('option', { name }).click();
      await page.getByLabel('Message', { exact: true }).fill(text);
      await page.getByRole('button', { name: 'Queue message' }).click();
      await expect(queue).toContainText(text);
    };
    /** Its reply goes on, and as a sync reads that, `act` comes first. */
    const reading = async (step: string, act: () => Promise<void>) => {
      let release = () => {};
      const released = new Promise<void>((done) => (release = done));
      const held = async (route: Route) => {
        await released;
        await route.continue();
      };
      await page.route('**/v1/state/chats', held, { times: 1 });
      const reads = page.waitForRequest('**/v1/state/chats');
      await writes(asked, step);
      await reads;
      await act();
      release();
    };
    // The user chooses another model and queues a message, and nobody else writes.
    await reading('Step 2', () => queues('Model Two', 'Then add tests'));
    await expect.poll(() => goes('Then add tests')).toEqual(['two']);
    // Once more, and moves the other chat to History. The computer writes both, the other one last,
    // which is all that the next sync's answer holds.
    await reading('Step 3', async () => {
      await queues('Model One', 'Then the docs');
      await page.locator('.conversation-item').filter({ hasText: 'Write the docs' }).hover();
      const move = page.getByRole('button', {
        name: 'Move Write the docs to history',
        exact: true,
      });
      await move.click();
      await writes(asked, 'Step 4');
      await writes(other, 'Step 2');
    });
    await expect.poll(() => goes('Then the docs')).toEqual(['one']);
    // The chat follows, with what the reply said there meanwhile.
    await expect.poll(async () => (await onRelay(asked)).settings.model).toBe('one');
    await expect.poll(async () => (await onRelay(other)).archived).toBe(true);
    const { workspace } = (await call('GET', 'state')) as { workspace: typeof shared };
    const texts = ['Then add tests', 'Then the docs'];
    expect(workspace.queuedMessages?.map((m) => m.text)).toEqual(texts);
    const there = workspace.conversations.find((c) => c.id === asked)!;
    expect(there.settings.model).toBe('one');
    // The first message goes with the later choice as well.
    expect(goes('Then add tests')).toEqual(['two', 'one']);
    expect(there.messages[1].blocks).toEqual(words('Step 4'));
    await expect(queue.getByRole('listitem')).toHaveCount(2);
  } finally {
    clearInterval(working);
    relay.closeAllConnections();
    await new Promise<void>((done) => relay.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});
