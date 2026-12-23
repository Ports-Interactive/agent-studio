import type { Page } from '@playwright/test';
import { installation, largeWorkspace } from './large-workspace';
import { mockAppCalls } from './desktop-helper';
import { workflowStore, type WorkflowStore } from '../src/lib/workflow-store';

// The desktop app as a mock that runs the replies of its chats itself, for the window's tests
// (tests/app-sends.spec.ts, tests/app-devices.spec.ts, tests/app-workflows.spec.ts).
export type Message = { id: string; role: string; status: string; runId?: string; blocks: any[] };
export type Chat = { id: string; title: string; messages: Message[] };
export type Workspace = { conversations: Chat[] } & Record<string, unknown>;

/** A workflow store in memory, as this computer's own keeps it in files (src/lib/workflow-store.ts). */
export function memoryWorkflows() {
  const files = new Map<string, string>();
  return workflowStore({
    read: async (name) => files.get(name),
    write: async (name, text) => void files.set(name, text),
    remove: async (name) => void files.delete(name),
    names: async () => [...files.keys()],
  });
}

/**
 * A desktop whose app records and sends its chats' replies itself. `paired`: it is connected to a
 * relay, whose chats its app syncs and whose other devices it answers
 * (src-tauri/core/src/devices.rs). `workflows`: its app runs the workflows of this store itself
 * and answers the window's requests of it (src-tauri/core/src/workflows/supervisor.rs).
 */
export async function desktop(
  page: Page,
  change: (workspace: Workspace) => void = () => {},
  { paired = false, workflows }: { paired?: boolean; workflows?: WorkflowStore } = {},
) {
  const workspace = largeWorkspace() as unknown as Workspace;
  change(workspace);
  await page.exposeFunction('savedWorkspace', () => workspace);
  await mockAppCalls(page);
  if (workflows)
    await page.exposeFunction('appWorkflowStore', async (request: any) => {
      const { op, ...asked } = request;
      return op === 'list'
        ? await workflows.list(asked.since)
        : op === 'read'
          ? await workflows.read(asked.ids, asked.events)
          : op === 'put'
            ? await workflows.put(asked)
            : await workflows.remove(asked.id, asked.expected);
    });
  const runsWorkflows = !!workflows;
  await page.addInitScript(
    ({ installation, paired, runsWorkflows }) => {
      if (window.top !== window) return;
      const w = window as any;
      w.isTauri = true;
      const heavy = (block: { type: string }) => block.type !== 'markdown';
      const lightMessage = (message: any) => {
        const { fileChanges, ...rest } = message;
        return { ...rest, blocks: message.blocks.filter((block: any) => !heavy(block)) };
      };
      const holdsWork = (message: any) => !!message.fileChanges || message.blocks.some(heavy);
      // The app's files, and the runs it has under way, each with the window following it.
      const store = {
        index: undefined as any,
        order: [] as string[],
        chats: new Map<string, any>(),
      };
      const files = new Map<string, number>();
      w.store = store;
      w.calls = [] as { command: string; args: any }[];
      w.called = (command: string) =>
        w.calls.filter((call: any) => call.command === command).map((call: any) => call.args);
      let writes = 0;
      const write = (chat: any) => {
        store.chats.set(chat.id, chat);
        files.set(chat.id, ++writes);
      };
      const open = async () => {
        if (store.index) return;
        const { conversations, ...index } = await w.savedWorkspace();
        store.index = index;
        store.order = conversations.map((c: any) => c.id);
        for (const conversation of conversations) write(conversation);
      };
      const bytes = (value: unknown) => new TextEncoder().encode(JSON.stringify(value)).buffer;
      const listeners = new Map<string, number[]>();
      let next = 0;
      const callbacks = new Map<number, (value: unknown) => void>();
      const emit = (event: string, payload: unknown) => {
        for (const handler of listeners.get(event) ?? [])
          callbacks.get(handler)?.({ event, id: handler, payload });
      };
      // The replies the app runs, by run: what each reported, and its end.
      type Run = {
        chat: string;
        events: unknown[];
        follow?: (event: unknown) => void;
        end: Promise<string>;
        finish: (end: string) => void;
        ended?: boolean;
        /** Another device asked for it. */
        asked?: boolean;
      };
      const runs = new Map<string, Run>();
      const begin = (chat: string, runId: string) => {
        let finish!: (end: string) => void;
        const end = new Promise<string>((resolve) => (finish = resolve));
        runs.set(runId, { chat, events: [], end, finish });
      };
      // The app adds a message and its running reply to a chat, as a send does.
      const join = (chatId: string, message: any, reply: any) => {
        const chat = store.chats.get(chatId);
        const there = new Set(chat.messages.map((m: any) => m.id));
        const added = [message, reply].filter((m) => m && !there.has(m.id));
        write({
          ...chat,
          archived: false,
          updatedAt: reply.createdAt,
          messages: [...chat.messages, ...added],
        });
      };
      const replyOf = (chatId: string, ids: { replyId: string; runId: string }, at: string) => ({
        id: ids.replyId,
        role: 'assistant',
        settings: store.chats.get(chatId).settings,
        modelName: 'Opus',
        executionLabel: 'Account 1 · Desktop / Windows',
        runId: ids.runId,
        promptTokensEstimate: 1234,
        blocks: [],
        status: 'running',
        createdAt: at,
      });
      // How the relay knows the other devices, and what the app has under way for them.
      w.heard = { peers: [] as unknown[], work: [] as any[] };
      // What the app tells of the workflows it runs.
      w.workflowsState = {
        mode: 'local',
        standIn: false,
        revision: 0,
        error: '',
        memoryError: '',
        watches: {},
        driving: [],
        running: 0,
        missions: {},
        own: [],
        looked: true,
        unheard: {},
      };
      w.outcome = { left: 0, notice: '', changed: [], removed: [], meta: false, whole: false };
      w.app = {
        /**
         * A phone sends a message to a chat, or starts one, and asks this computer for the reply:
         * the app's sync brings the chat, or is to bring it `later`, and the app begins the reply.
         */
        phoneSends(chat: any, text: string, later = false) {
          const at = new Date().toISOString();
          const ids = { replyId: crypto.randomUUID(), runId: crypto.randomUUID() };
          const message = {
            id: crypto.randomUUID(),
            role: 'user',
            blocks: [{ type: 'markdown', text }],
            status: 'complete',
            createdAt: at,
          };
          const sync = () => {
            if (!store.order.includes(chat.id)) {
              store.order.push(chat.id);
              write(chat);
            }
            join(chat.id, message, replyOf(chat.id, ids, at));
            emit('studio-sync', { chats: [chat.id], removed: [], meta: false });
          };
          begin(chat.id, ids.runId);
          runs.get(ids.runId)!.asked = true;
          w.heard.work = [{ id: ids.runId, method: 'run', conversationId: chat.id, holds: true }];
          if (!later) sync();
          emit('studio-reply', { conversationId: chat.id, runId: ids.runId });
          w.syncs = sync;
          return ids.runId;
        },
        reports(runId: string, event: any) {
          const run = runs.get(runId)!;
          run.events.push(event);
          run.follow?.(event);
        },
        /** The reply ends, saved by the app before its window hears of it, at once unless told. */
        ends(runId: string, status = 'complete', heard = true) {
          const run = runs.get(runId)!;
          const chat = store.chats.get(run.chat);
          write({
            ...chat,
            messages: chat.messages.map((m: any) => (m.runId === runId ? { ...m, status } : m)),
          });
          run.ended = true;
          w.heard.work = w.heard.work.filter((work: any) => work.id !== runId);
          w.hear = () => run.finish(status);
          if (heard) w.hear();
        },
        /** An agent's call of a tool this window answers. */
        calls(call: unknown) {
          emit('studio-workflow-call', call);
        },
        /** What the app's workflows came to, as it tells its window. */
        workflows(change: Record<string, unknown>) {
          w.workflowsState = { ...w.workflowsState, ...change };
          emit('studio-workflows', w.workflowsState);
        },
        /** Holds the chat's queue, as the app does once a reply stops or fails. */
        holds(chatId: string) {
          store.index = {
            ...store.index,
            queuedMessages: store.index.queuedMessages.map((m: any) =>
              m.conversationId === chatId ? { ...m, held: true } : m,
            ),
          };
          emit('studio-sync', { chats: [], removed: [], meta: true });
        },
        /** Sends the chat's next queued message by itself, as the app does once a reply ends. */
        sendsQueued(chatId: string, told = true) {
          const queue = store.index.queuedMessages ?? [];
          const item = queue.find((m: any) => m.conversationId === chatId && !m.held);
          store.index = { ...store.index, queuedMessages: queue.filter((m: any) => m !== item) };
          const at = new Date().toISOString();
          const ids = { replyId: crypto.randomUUID(), runId: crypto.randomUUID() };
          const message = {
            id: crypto.randomUUID(),
            role: 'user',
            blocks: [{ type: 'markdown', text: item.text }],
            status: 'complete',
            createdAt: at,
          };
          begin(chatId, ids.runId);
          join(chatId, message, replyOf(chatId, ids, at));
          if (told) {
            emit('studio-sync', { chats: [chatId], removed: [], meta: true });
            emit('studio-reply', { conversationId: chatId, runId: ids.runId });
          }
          w.sentItems = [...(w.sentItems ?? []), item.id];
          return ids.runId;
        },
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
          w.calls.push({ command, args });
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
              // The app may begin a reply while the window reads the chats.
              w.whileReading?.();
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
              const { conversations, changed } = w.studioChange(
                store.chats,
                args,
                (message: any, kept: any) => ({
                  ...message,
                  blocks: kept.blocks,
                  ...(kept.fileChanges ? { fileChanges: kept.fileChanges } : {}),
                }),
              );
              // A queued message the app sent meanwhile stays gone, as its merge keeps it.
              const gone = new Set(w.sentItems ?? []);
              store.index = {
                ...args.index,
                ...(args.index.queuedMessages
                  ? {
                      queuedMessages: args.index.queuedMessages.filter((m: any) => !gone.has(m.id)),
                    }
                  : {}),
              };
              store.order = args.order;
              for (const chat of conversations) if (changed.includes(chat.id)) write(chat);
              return JSON.stringify(args.changes ?? []).length;
            }
            case 'adopt_chats':
              return bytes({
                chats: [...args.whole, ...args.light].map((id: string) => {
                  const chat = store.chats.get(id);
                  if (!chat) return { id, file: null, chat: null };
                  const light = args.light.includes(id);
                  return {
                    id,
                    file: `${id}.${files.get(id)}.json`,
                    chat: light ? { ...chat, messages: chat.messages.map(lightMessage) } : chat,
                    kept: light ? chat.messages.filter(holdsWork).map((m: any) => m.id) : [],
                  };
                }),
                ...(args.meta ? { index: store.index } : {}),
              });
            case 'app_records_replies':
            case 'app_sends_messages':
              return true;
            case 'app_syncs_chats':
            case 'app_answers_devices':
              return paired;
            case 'app_runs_workflows':
              return runsWorkflows;
            case 'workflow_store':
              // Answered from the store the app says it reads.
              return {
                ...(await w.appWorkflowStore(args.request)),
                store: w.workflowsState.mode === 'relay' ? 'relay' : 'local',
              };
            case 'workflows_state':
              return w.workflowsState;
            case 'relay_resume':
              return paired ? 'https://relay.test' : null;
            case 'relay_sync':
              return w.outcome;
            case 'relay_devices':
              return w.heard;
            case 'work_for_devices':
              return w.heard.work;
            case 'relay_request':
              return {
                status: 200,
                body:
                  args.path === 'v1/state/revision'
                    ? { instanceId: '33333333-3333-4333-8333-333333333333', revision: 1, images: 1 }
                    : {},
              };
            case 'send_message': {
              const { ask } = args;
              if (w.answerSends) await w.answerSends;
              if (w.busy) return { kind: 'busy' };
              const reply = replyOf(ask.conversationId, ask, ask.at);
              begin(ask.conversationId, ask.runId);
              join(ask.conversationId, ask.message, reply);
              w.run = ask.runId;
              return { kind: 'sent', reply };
            }
            case 'follow_run': {
              const run = runs.get(args.runId);
              if (!run) throw 'This response is no longer running.';
              const channel = args.onEvent.id;
              let index = 0;
              run.follow = (event: unknown) =>
                callbacks.get(channel)?.({
                  message: { events: [event], seq: index + 1 },
                  index: index++,
                });
              for (const event of run.events) run.follow(event);
              return run.end;
            }
            case 'live_runs':
              // Replies a window that starts over finds under way.
              await open();
              w.atStart?.();
              return [...runs].map(([runId, run]) => ({
                runId,
                conversationId: run.chat,
                job: !!run.asked,
                ended: !!run.ended,
                seq: run.events.length,
              }));
            case 'hold_queued': {
              const held = (store.index.queuedMessages ?? []).filter((m: any) =>
                args.ids.includes(m.id),
              );
              store.index = {
                ...store.index,
                queuedMessages: (store.index.queuedMessages ?? []).map((m: any) =>
                  args.ids.includes(m.id) ? { ...m, held: true } : m,
                ),
              };
              return held.map((m: any) => m.id);
            }
            case 'cancel_run':
              if (runs.has(args.runId) && !runs.get(args.runId)!.ended)
                w.app.ends(args.runId, 'cancelled');
              return;
            case 'desktop_notification_settings':
              return { enabled: true, sound: true };
            case 'plugin:window|is_maximized':
              return false;
            case 'plugin:event|listen':
              listeners.set(args.event, [...(listeners.get(args.event) ?? []), args.handler]);
              return args.handler;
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
            case 'generate_folder_icon':
              throw new Error('Synthetic title unavailable');
          }
        },
      };
    },
    { installation, paired, runsWorkflows },
  );
  return workspace;
}

export const loading = { timeout: 20_000 };
/** The arguments of each call the window made of this command. */
export const called = (page: Page, command: string): Promise<any[]> =>
  page.evaluate((command) => (window as any).called(command), command);
/** Opens a chat the app's start left in History. */
export async function openChat(page: Page, chat: { title: string }) {
  await page.getByRole('tab', { name: /^History/ }).click();
  await page
    .locator('.conversation-item')
    .filter({ has: page.getByText(chat.title, { exact: true }) })
    .click(loading);
}
