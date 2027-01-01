import { test, expect, type Page } from '@playwright/test';
import { installation, largeWorkspace } from './large-workspace';
import { mockAppCalls } from './desktop-helper';

// A desktop whose app syncs the chats with the relay itself (src-tauri/core/src/relay_sync.rs,
// docs/decisions/one-core.md): the window sends only its heartbeat and takes its jobs, never
// reads or writes the relay's chats or the sync checkpoint, and takes in what the app's sync saved,
// naming each copy it took in its next change so the app merges any change built on an older one.
const newChat = 'a1000000-0000-4000-8000-000000000001';

type Chat = { id: string; title: string; messages: any[] };

async function desktop(page: Page, phone?: string) {
  const workspace = largeWorkspace();
  await page.exposeFunction('savedWorkspace', () => workspace);
  await mockAppCalls(page);
  await page.addInitScript(
    ({ installation, phone }) => {
      if (window.top !== window) return;
      const w = window as any;
      w.isTauri = true;
      const heavy = (block: { type: string }) => block.type !== 'markdown';
      const lightMessage = (message: any) => {
        const { fileChanges, ...rest } = message;
        return { ...rest, blocks: message.blocks.filter((block: any) => !heavy(block)) };
      };
      const holdsWork = (message: any) => !!message.fileChanges || message.blocks.some(heavy);
      // The workspace's files: everything but the chats, their order, each chat whole, and the
      // number of the file each was last written to.
      const store = {
        index: undefined as any,
        order: [] as string[],
        chats: new Map<string, any>(),
        files: new Map<string, number>(),
      };
      w.store = store;
      let writes = 0;
      const write = (chat: any) => {
        store.chats.set(chat.id, chat);
        store.files.set(chat.id, ++writes);
      };
      const file = (id: string) =>
        store.files.has(id) ? `${id}.${store.files.get(id)}.json` : null;
      // What the app's sync saved, as a test puts it there: the window hears of it by an event.
      w.syncSaved = (chat: any) => {
        if (!store.order.includes(chat.id)) store.order.push(chat.id);
        write(chat);
      };
      w.syncRemoved = (id: string) => {
        store.order = store.order.filter((other) => other !== id);
        store.chats.delete(id);
        store.files.delete(id);
      };
      // What the window asked of the app and of the relay.
      w.calls = [] as string[];
      w.requests = [] as string[];
      w.changes = [] as any[];
      w.outcome = { left: 0, notice: '', changed: [], removed: [], meta: false, whole: false };
      const open = async () => {
        if (store.index) return;
        const { conversations, ...index } = await w.savedWorkspace();
        store.index = index;
        store.order = conversations.map((c: any) => c.id);
        for (const conversation of conversations) write(conversation);
        // The first poll of the app's sync takes in a chat another device made.
        if (phone)
          w.phoneChat = { ...conversations[0], id: phone, title: 'From the phone', messages: [] };
      };
      const bytes = (value: unknown) => new TextEncoder().encode(JSON.stringify(value)).buffer;
      const listeners = new Map<string, number[]>();
      let next = 0;
      const callbacks = new Map<number, (value: unknown) => void>();
      w.emitTauri = (event: string, payload: unknown) => {
        for (const handler of listeners.get(event) ?? [])
          callbacks.get(handler)?.({ event, id: handler, payload });
      };
      const status = (id: string) => ({
        id,
        installed: true,
        auth: 'ready',
        version: 'Synthetic CLI',
        detail: 'Verified fixture',
        location: 'Windows',
      });
      w.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: 'main' } },
        transformCallback(callback: (value: unknown) => void) {
          callbacks.set(++next, callback);
          return next;
        },
        unregisterCallback() {},
        async invoke(command: string, args: any) {
          args = w.studioCallArguments(command, args);
          w.calls.push(command);
          switch (command) {
            case 'get_installation':
              return installation;
            case 'open_workspace':
              await open();
              return {
                parts: {
                  rest: store.index,
                  chats: store.order.map((id) => [id, JSON.stringify(store.chats.get(id)).length]),
                  read: writes,
                  light: true,
                },
              };
            case 'read_workspace_chats':
              return bytes(
                args.ids.map((id: string) => {
                  const chat = store.chats.get(id);
                  return {
                    chat: { ...chat, messages: chat.messages.map(lightMessage) },
                    kept: chat.messages.filter(holdsWork).map((m: any) => m.id),
                  };
                }),
              );
            case 'read_saved_chats':
              return bytes(args.ids.map((id: string) => store.chats.get(id) ?? null));
            case 'stage_workspace_changes':
              return w.studioStage(args);
            case 'change_workspace': {
              w.changes.push(args);
              const { conversations, changed } = w.studioChange(
                store.chats,
                args,
                (message: any, kept: any) => ({ ...message, blocks: kept.blocks }),
              );
              store.index = args.index;
              store.order = args.order;
              const now = new Map(conversations.map((c: any) => [c.id, c]));
              for (const id of [...store.chats.keys()]) if (!now.has(id)) store.chats.delete(id);
              for (const chat of conversations)
                if (changed.includes(chat.id)) write(chat);
                else store.chats.set(chat.id, chat);
              return JSON.stringify(args.changes ?? []).length;
            }
            // The app syncs: it says so, then its poll's outcome and its saved copies to take.
            case 'app_syncs_chats':
              return true;
            case 'relay_sync': {
              if (w.phoneChat) {
                w.syncSaved(w.phoneChat);
                w.outcome = { ...w.outcome, changed: [w.phoneChat.id] };
                w.phoneChat = undefined;
              }
              const outcome = w.outcome;
              w.outcome = {
                left: 0,
                notice: '',
                changed: [],
                removed: [],
                meta: false,
                whole: false,
              };
              return outcome;
            }
            case 'adopt_chats':
              return bytes({
                chats: [...args.whole, ...args.light].map((id: string) => {
                  const chat = store.chats.get(id);
                  if (!chat) return { id, file: null, chat: null };
                  const light = args.light.includes(id);
                  return {
                    id,
                    file: file(id),
                    chat: light ? { ...chat, messages: chat.messages.map(lightMessage) } : chat,
                    kept: light ? chat.messages.filter(holdsWork).map((m: any) => m.id) : [],
                  };
                }),
                ...(args.meta ? { index: store.index } : {}),
              });
            case 'relay_resume':
              if (w.keyless) throw w.keyless;
              return 'https://relay.test';
            case 'relay_request': {
              w.requests.push(`${args.method} ${args.path}`);
              if (args.path === 'v1/state/revision')
                return {
                  status: 200,
                  body: {
                    instanceId: '33333333-3333-4333-8333-333333333333',
                    workspaceId: 'owner',
                    revision: 1,
                    images: 1,
                    light: 1,
                    pages: 1,
                  },
                };
              if (args.path === 'v1/heartbeat' || args.path === 'v1/jobs')
                return { status: 200, body: [] };
              return { status: 200, body: {} };
            }
            // A window loaded again in the same start of the app, where a test says so.
            case 'app_session':
              return w.session;
            case 'run_agent':
              (w.runs ??= []).push(args.request);
              return new Promise(() => {});
            case 'desktop_notification_settings':
              return { enabled: true, sound: true };
            case 'plugin:window|is_maximized':
              return false;
            case 'plugin:event|listen': {
              listeners.set(args.event, [...(listeners.get(args.event) ?? []), args.handler]);
              return args.handler;
            }
            case 'live_account_updates':
            case 'background_work':
              return [];
            case 'discover_wsl':
              return { distributions: [], warning: null };
            case 'inspect_environment_clis':
              return ['codex', 'claude', 'gemini'].map((id) => ({
                id,
                path: `C:\\CLIs\\${id}.exe`,
              }));
            case 'detect_providers':
              return ['codex', 'claude', 'gemini'].map(status);
            case 'detect_connection':
            case 'detect_environment_login':
              return status(args.provider);
            case 'list_models': {
              const model = (id: string, name: string) => ({
                id,
                name,
                reasoningLevels: ['low', 'medium', 'high'],
                defaultReasoning: 'medium',
              });
              return {
                claude: [model('', 'CLI default'), model('opus', 'Opus')],
                codex: [model('', 'CLI default')],
                gemini: [model('', 'CLI default')],
              };
            }
            case 'read_usage':
              return {
                provider: args.provider,
                checkedAt: Date.now() / 1000,
                windows: [],
                context: null,
                detail: 'Fixture',
              };
            case 'generate_title':
              throw new Error('Synthetic title unavailable');
          }
        },
      };
    },
    { installation, phone },
  );
  return { workspace };
}

const row = (page: Page, title: string) =>
  page.locator('.conversation-item').filter({ has: page.getByText(title, { exact: true }) });
// The chats saved before this start of the app are listed in History.
async function history(page: Page) {
  await page.getByRole('tab', { name: /^History/ }).click();
}
// The workspace is large, and the relay connection follows its load.
const loading = { timeout: 20_000 };

test('the window leaves the sync to its app and takes in what the sync saved', async ({ page }) => {
  await desktop(page, newChat);
  await page.goto('/');
  await expect(row(page, 'From the phone')).toBeVisible(loading);
  const calls: string[] = await page.evaluate(() => (window as any).calls);
  expect(calls).toContain('relay_sync');
  expect(calls).toContain('adopt_chats');
  // The window neither reads nor writes the checkpoint, and syncs no chat with the relay itself.
  for (const own of [
    'open_sync_state',
    'save_sync_state',
    'unsynced_chats',
    'read_checkpoint_chats',
  ])
    expect(calls).not.toContain(own);
  const requests: string[] = await page.evaluate(() => (window as any).requests);
  for (const request of requests)
    expect(request).not.toMatch(/^(GET|POST|PUT) v1\/state(\/(manifest|chats|patch|meta))?$/);
});

test('a computer that lost the relay’s key claims to look for no relay', async ({ page }) => {
  await desktop(page);
  const lost = 'The relay’s key was not found in this Mac’s keychain. Set up sync again.';
  await page.addInitScript((lost) => ((window as any).keyless = lost), lost);
  await page.goto('/');
  await page.locator('.connections-button').click();
  const sync = page.getByRole('region', { name: 'Workspace sync' });
  await expect(sync.getByRole('alert')).toHaveText(lost, loading);
  await expect(sync.locator('.connection-badge')).toHaveText('Local only');
  await expect(sync.getByRole('button', { name: 'Set up sync' })).toBeVisible();
});

test('a chat the sync saved replaces the window’s copy, and its next change names it', async ({
  page,
}) => {
  const { workspace } = await desktop(page);
  await page.goto('/');
  const chat = workspace.conversations[2] as Chat;
  await history(page);
  await expect(row(page, chat.title)).toBeVisible(loading);
  // The app's sync saves the chat renamed on another device, and tells the window.
  await page.evaluate((chat) => {
    const w = window as any;
    w.syncSaved({ ...w.store.chats.get(chat.id), title: 'Renamed elsewhere' });
    w.emitTauri('studio-sync', { chats: [chat.id], removed: [], meta: false });
  }, chat);
  await expect(row(page, 'Renamed elsewhere')).toBeVisible();
  // The window's next change names the copy it took, by the file it was read from.
  const file: string = await page.evaluate(
    (id) => `${id}.${(window as any).store.files.get(id)}.json`,
    chat.id,
  );
  await row(page, 'Renamed elsewhere').click({ button: 'right' });
  await page
    .getByRole('menu', { name: 'Actions for Renamed elsewhere' })
    .getByRole('menuitem', { name: 'Pin' })
    .click();
  await expect
    .poll(() =>
      page.evaluate(() => (window as any).changes.flatMap((change: any) => change.adopted ?? [])),
    )
    .toContainEqual({ id: chat.id, file });
});

test('a chat started on another computer brings its reply back after a reload', async ({ page }) => {
  const { workspace } = await desktop(page);
  const [starter, review] = workspace.conversations.slice(20) as any[];
  const server = {
    id: 'a1000000-0000-4000-8000-000000000002',
    computerId: 'a1000000-0000-4000-8000-000000000003',
  };
  const account = 'a1000000-0000-4000-8000-000000000004';
  const connectionId = 'a1000000-0000-4000-8000-000000000005';
  const { fleet } = workspace as any;
  fleet.computers.push({ id: server.computerId, name: 'Server' });
  fleet.environments.push({ ...server, name: 'Server', platform: 'linux' });
  fleet.accounts.push({ id: account, name: 'Server', provider: 'claude', purpose: 'personal' });
  fleet.connections.push({
    id: connectionId,
    environmentId: server.id,
    accountId: account,
    profile: 'isolated',
  });
  // Its reply goes on there, as this computer last heard.
  Object.assign(review, {
    title: 'Review on the server',
    settings: { ...review.settings, connectionId },
    location: { computerId: server.computerId, environmentId: server.id, path: '/srv/app' },
    startedBy: { chatId: starter.id },
  });
  const [task, reply] = review.messages;
  task.senders = [{ chatId: starter.id, name: starter.title }];
  Object.assign(reply, { status: 'running', blocks: [], settings: review.settings });
  // The window before this one had yet to hear of it.
  await page.addInitScript((unheard) => {
    const id = 'a1000000-0000-4000-8000-000000000006';
    (window as any).session = { id, startedAt: Date.now(), reloaded: true };
    localStorage.setItem('agent-studio.unheard-chats', JSON.stringify(unheard));
  }, { [review.id]: reply.runId });
  await page.goto('/');
  const entry = page.locator('.conversation-entry').filter({ has: row(page, starter.title) });
  await expect(entry.locator('.subchat-item')).toBeVisible(loading);
  // Read as interrupted until the sync says how it stands, it wakes nobody.
  const runs = () => page.evaluate(() => (window as any).runs ?? []) as Promise<any[]>;
  await page.waitForTimeout(500);
  expect(await runs()).toEqual([]);
  // The server's app ended it, and this computer's sync brings that.
  await page.evaluate((id) => {
    const w = window as any;
    const chat = structuredClone(w.store.chats.get(id));
    Object.assign(chat.messages[1], {
      status: 'complete',
      blocks: [{ type: 'markdown', text: 'Two bugs.' }],
    });
    w.syncSaved(chat);
    w.emitTauri('studio-sync', { chats: [id], removed: [], meta: false });
  }, review.id);
  await expect.poll(async () => (await runs()).length).toBe(1);
  const [woken] = await runs();
  expect(woken.conversationId).toBe(starter.id);
  expect(woken.messages.at(-1).text).toContain(
    'The chat "Review on the server" (id ' + review.id + '), which you started, has finished.',
  );
  expect(woken.messages.at(-1).text).toContain('Two bugs.');
  await page.waitForTimeout(500);
  expect(await runs()).toHaveLength(1);
});

test('a chat the sync removed leaves the window', async ({ page }) => {
  const { workspace } = await desktop(page);
  await page.goto('/');
  const chat = workspace.conversations[3] as Chat;
  await history(page);
  await expect(row(page, chat.title)).toBeVisible(loading);
  await page.evaluate((id) => {
    const w = window as any;
    w.syncRemoved(id);
    w.emitTauri('studio-sync', { chats: [], removed: [id], meta: false });
  }, chat.id);
  await expect(row(page, chat.title)).toHaveCount(0);
  // And the window tells the app it took that with its next change.
  await row(page, (workspace.conversations[4] as Chat).title).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Pin' }).click();
  await expect
    .poll(() =>
      page.evaluate(() => (window as any).changes.flatMap((change: any) => change.adopted ?? [])),
    )
    .toContainEqual({ id: chat.id, file: null });
});
