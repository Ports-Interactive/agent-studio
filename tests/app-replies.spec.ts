import { test, expect, type Page } from '@playwright/test';
import { installation, largeWorkspace } from './large-workspace';
import { mockAppCalls } from './desktop-helper';

// A desktop whose app records the replies it runs in their chats itself
// (src-tauri/core/src/reply_record.rs, docs/RUST-MIGRATION.md, ticket 4): the window shows what a
// reply reports and leaves the reply out of the changes it asks for while it runs, a question
// included, and sends its copy of the reply once it ended, which the app merges with its own.
type Chat = { id: string; title: string; messages: any[] };
type Change = { id: string; whole?: Chat; put?: any[] };

async function desktop(page: Page, { records }: { records: boolean }) {
  const workspace = largeWorkspace();
  await page.exposeFunction('savedWorkspace', () => workspace);
  await mockAppCalls(page);
  await page.addInitScript(
    ({ installation, records }) => {
      if (window.top !== window) return;
      const w = window as any;
      w.isTauri = true;
      const heavy = (block: { type: string }) => block.type !== 'markdown';
      const lightMessage = (message: any) => {
        const { fileChanges, ...rest } = message;
        return { ...rest, blocks: message.blocks.filter((block: any) => !heavy(block)) };
      };
      const holdsWork = (message: any) => !!message.fileChanges || message.blocks.some(heavy);
      const store = { index: undefined as any, order: [] as string[], chats: new Map() };
      w.store = store;
      w.changes = [] as any[];
      let writes = 0;
      const open = async () => {
        if (store.index) return;
        const { conversations, ...index } = await w.savedWorkspace();
        store.index = index;
        store.order = conversations.map((c: any) => c.id);
        for (const conversation of conversations) store.chats.set(conversation.id, conversation);
      };
      const bytes = (value: unknown) => new TextEncoder().encode(JSON.stringify(value)).buffer;
      let next = 0;
      const callbacks = new Map<number, (value: unknown) => void>();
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
              const { conversations } = w.studioChange(
                store.chats,
                args,
                (message: any, kept: any) => ({ ...message, blocks: kept.blocks }),
              );
              store.index = args.index;
              store.order = args.order;
              store.chats = new Map(conversations.map((c: any) => [c.id, c]));
              writes++;
              return JSON.stringify(args.changes ?? []).length;
            }
            // The app says it records replies, or does not know the question.
            case 'app_records_replies':
              if (records) return true;
              throw new Error(`Unknown command ${command}`);
            case 'run_agent': {
              w.reply = args.request.assistantId;
              const channel = args.onEvent.id;
              let index = 0;
              w.emitEvent = (event: unknown) =>
                callbacks.get(channel)?.({
                  message: { events: [event], seq: index + 1 },
                  index: index++,
                });
              w.emitEvent({ kind: 'activity', text: 'Starting the provider CLI' });
              return new Promise((resolve) => (w.finishReply = () => resolve('complete')));
            }
            case 'cancel_run':
              return;
            case 'desktop_notification_settings':
              return { enabled: true, sound: true };
            case 'plugin:window|is_maximized':
              return false;
            case 'plugin:event|listen':
              return args.handler;
            case 'live_account_updates':
            case 'background_work':
            case 'live_runs':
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
            case 'generate_folder_icon':
              throw new Error('Synthetic title unavailable');
          }
        },
      };
    },
    { installation, records },
  );
  return { workspace };
}

const loading = { timeout: 20_000 };
const question = {
  id: 'b1000000-0000-4000-8000-000000000001',
  revision: 1,
  status: 'pending',
  questions: [
    {
      id: 'which',
      header: 'Tests',
      question: 'Which tests should run?',
      options: [{ label: 'All of them', description: '' }],
      multiSelect: false,
    },
  ],
};

/** Starts a reply in a chat and streams part of it, a question among it. */
async function reply(page: Page, workspace: { conversations: Chat[] }) {
  const chat = workspace.conversations[1];
  await page.getByRole('tab', { name: /^History/ }).click();
  await page
    .locator('.conversation-item')
    .filter({ has: page.getByText(chat.title, { exact: true }) })
    .click(loading);
  await page.getByLabel('Message', { exact: true }).fill('Run the tests');
  await page.getByLabel('Message', { exact: true }).press('Enter');
  await expect.poll(() => page.evaluate(() => typeof (window as any).emitEvent)).toBe('function');
  // The changes the window asked for before the reply reported anything: the message and the
  // reply's place in the chat.
  const started = (await page.evaluate(() => (window as any).changes.length)) as number;
  await page.evaluate((question) => {
    const w = window as any;
    const call = { id: 'claude:tests', category: 'tool', name: 'Run command', commandRun: true };
    w.emitEvent({ kind: 'tool', tool: { ...call, revision: 1, status: 'running' } });
    w.emitEvent({ kind: 'tool', tool: { ...call, revision: 2, status: 'complete' } });
    w.emitEvent({ kind: 'text', text: 'The tests ran.' });
    w.emitEvent({ kind: 'question', question });
  }, question);
  await expect(page.getByText('Which tests should run?')).toBeVisible();
  const id = (await page.evaluate(() => (window as any).reply)) as string;
  return { chat, id, started };
}

/** The copies of the reply `id` that changes after the `from`th carried, as each held it. */
async function carried(page: Page, id: string, from: number) {
  const changes = (await page.evaluate(() => (window as any).changes)) as { changes?: Change[] }[];
  return changes
    .slice(from)
    .flatMap((asked) => asked.changes ?? [])
    .flatMap((change) => [...(change.put ?? []), ...(change.whole?.messages ?? [])])
    .filter((message) => message.id === id);
}

test('the window shows a reply its app records and leaves it to the app until it ends', async ({
  page,
}) => {
  const { workspace } = await desktop(page, { records: true });
  await page.goto('/');
  const { id, started } = await reply(page, workspace as { conversations: Chat[] });
  // A question saves at once, which the app does: the window sends nothing of the reply.
  await page.waitForTimeout(1_500);
  expect(await carried(page, id, started)).toEqual([]);
  await page.evaluate(() => (window as any).finishReply());
  // Ended, the reply goes with the window's next change, for the app to merge with its own.
  await expect
    .poll(async () => (await carried(page, id, started)).map((message) => message.status))
    .toContain('complete');
});

test('a window whose app does not record replies saves them itself', async ({ page }) => {
  const { workspace } = await desktop(page, { records: false });
  await page.goto('/');
  const { id, started } = await reply(page, workspace as { conversations: Chat[] });
  // The question is saved at once, with the reply as it stands.
  await expect
    .poll(async () =>
      (await carried(page, id, started)).some((message) =>
        JSON.stringify(message).includes('Which tests should run?'),
      ),
    )
    .toBe(true);
  await page.evaluate(() => (window as any).finishReply());
});
