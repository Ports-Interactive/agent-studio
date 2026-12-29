import { test, expect, type Page } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createRelay } from '../relay/server';
import { installation, largeWorkspace } from './large-workspace';
import { mockAppCalls } from './desktop-helper';

// A desktop whose app keeps every chat whole in a file of its own and hands the window each
// without the work of its replies (src-tauri/core/src/light.rs, src/lib/kept-work.ts), paired with a
// real relay. Whatever the window saves or syncs, no reply's recorded work may go missing: on
// 2026-12-07 that work was 851 of the 878 MB the window held. See
// docs/decisions/a-file-for-each-chat.md.
const token = 'synthetic-light-desktop-relay-key-for-browser-checks';
const other = '00000000-0000-4000-8000-00000000abcd';

type Chat = { id: string; title: string; archived?: boolean; messages: any[] };
/** How many calls, comments and reasoning blocks, and recorded file edits, these chats hold. */
const work = (chats: Chat[]) =>
  chats.reduce(
    (sum, chat) =>
      sum +
      chat.messages.reduce(
        (count: number, message) =>
          count +
          message.blocks.filter((block: { type: string }) => block.type !== 'markdown').length +
          (message.fileChanges?.edits.length ?? 0),
        0,
      ),
    0,
  );

async function desktop(page: Page) {
  const directory = mkdtempSync(join(tmpdir(), 'agent-studio-light-'));
  const relay = createRelay({ token, directory });
  await new Promise<void>((resolve) => relay.listen(0, '127.0.0.1', resolve));
  const origin = `http://127.0.0.1:${(relay.address() as { port: number }).port}`;
  const requests: string[] = [];
  await page.exposeFunction('relayBridge', async (method: string, path: string, body?: unknown) => {
    requests.push(`${method} ${path}`);
    const response = await fetch(`${origin}/${path}`, {
      method,
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': installation.id,
        'content-type': 'application/json',
      },
      body: body == null ? undefined : JSON.stringify(body),
    });
    return { status: response.status, body: await response.json() };
  });
  const workspace = largeWorkspace();
  await page.exposeFunction('savedWorkspace', () => workspace);
  // What the app's files hold, which a window that loads again finds as it left them.
  let kept: unknown = null;
  await page.exposeFunction('keptFiles', () => kept);
  await page.exposeFunction('keepFiles', (files: unknown) => void (kept = files));
  await mockAppCalls(page);
  await page.addInitScript(
    ({ installation, origin }) => {
      if (window.top !== window) return;
      const w = window as any;
      w.isTauri = true;
      const heavy = (block: { type: string }) => block.type !== 'markdown';
      const lightMessage = (message: any) => {
        const { fileChanges, ...rest } = message;
        return { ...rest, blocks: message.blocks.filter((block: any) => !heavy(block)) };
      };
      const holdsWork = (message: any) => !!message.fileChanges || message.blocks.some(heavy);
      const text = (message: any) =>
        JSON.stringify(message.blocks.filter((block: any) => !heavy(block)));
      // The same JSON whatever the order of its fields, as the app compares two files.
      const canonical = (value: any): string =>
        Array.isArray(value)
          ? `[${value.map(canonical).join(',')}]`
          : value && typeof value === 'object'
            ? `{${Object.keys(value)
                .filter((key) => value[key] !== undefined)
                .sort()
                .map((key) => `${JSON.stringify(key)}:${canonical(value[key])}`)
                .join(',')}}`
            : JSON.stringify(value);
      // The workspace's files: everything but the chats, their order, and each chat whole.
      const store = {
        index: undefined as any,
        order: [] as string[],
        chats: new Map<string, any>(),
      };
      w.store = store;
      // What the window asked of the app, and what it sent.
      w.asked = { light: 0, whole: [] as string[], checkpoint: [] as string[], unsynced: 0 };
      w.saves = { workspace: 0, sync: 0, restored: 0, refused: 0, sent: [] as string[][] };
      let sync: any = null;
      w.checkpoint = () => sync;
      const open = async () => {
        if (store.index) return;
        const kept = await w.keptFiles();
        const { conversations, ...index } = kept?.workspace ?? (await w.savedWorkspace());
        store.index = index;
        store.order = conversations.map((c: any) => c.id);
        store.chats = new Map(conversations.map((c: any) => [c.id, c]));
        sync = kept?.sync ?? null;
      };
      const keep = () =>
        w.keepFiles({
          workspace: {
            ...store.index,
            conversations: store.order.map((id) => store.chats.get(id)),
          },
          sync,
        });
      const status = (id: string) => ({
        id,
        installed: true,
        auth: 'ready',
        version: 'Synthetic CLI',
        detail: 'Verified fixture',
        location: 'Windows',
      });
      const bytes = (value: unknown) => new TextEncoder().encode(JSON.stringify(value)).buffer;
      let next = 0;
      const callbacks = new Map<number, (value: unknown) => void>();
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
                  read: w.saves.workspace,
                  light: true,
                },
              };
            case 'read_workspace_chats':
              if (!args.light) throw 'The window read its chats whole.';
              w.asked.light += args.ids.length;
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
              w.asked.whole.push(...args.ids);
              await w.arrival;
              return bytes(args.ids.map((id: string) => store.chats.get(id) ?? null));
            case 'save_workspace':
            case 'save_workspace_patch':
              throw 'The window saved its chats itself.';
            case 'stage_workspace_changes':
              return w.studioStage(args);
            case 'change_workspace': {
              const changes: any[] = args.changes;
              // Each message sent light gets the work its file keeps, as light.rs puts it back.
              const restored = new Set<string>();
              let conversations: any[];
              try {
                ({ conversations } = w.studioChange(
                  store.chats,
                  args,
                  (message: any, kept: any) => {
                    if (holdsWork(message) || text(kept) !== text(message)) return undefined;
                    return {
                      ...message,
                      blocks: kept.blocks,
                      ...(kept.fileChanges ? { fileChanges: kept.fileChanges } : {}),
                    };
                  },
                ));
              } catch (error) {
                if (String(error).startsWith('These chats must be saved whole:'))
                  w.saves.refused++;
                throw error;
              }
              for (const change of changes) if (change.kept?.length) restored.add(change.id);
              w.saves.restored += restored.size;
              store.chats = new Map(conversations.map((c: any) => [c.id, c]));
              store.index = args.index;
              store.order = args.order;
              w.saves.workspace++;
              w.saves.sent.push(changes.map((c: any) => c.id));
              await keep();
              return JSON.stringify(changes).length;
            }
            case 'open_sync_state': {
              await open();
              if (!sync) return { whole: null };
              const { conversations, ...base } = sync.base;
              return {
                parts: {
                  rest: { ...sync, base },
                  chats: conversations.map((c: any) => [c.id, JSON.stringify(c).length]),
                  read: 1,
                  light: true,
                },
              };
            }
            case 'read_sync_state_chats': {
              const held = new Map<string, any>(sync.base.conversations.map((c: any) => [c.id, c]));
              return bytes(
                args.ids.map((id: string) => {
                  const chat = held.get(id);
                  return args.light ? { ...chat, messages: chat.messages.map(lightMessage) } : chat;
                }),
              );
            }
            case 'close_sync_state':
              return;
            case 'read_checkpoint_chats': {
              w.asked.checkpoint.push(...args.ids);
              const held = new Map<string, any>(
                (sync?.base.conversations ?? []).map((c: any) => [c.id, c]),
              );
              return bytes(args.ids.map((id: string) => held.get(id) ?? null));
            }
            case 'unsynced_chats': {
              w.asked.unsynced++;
              const held = new Map<string, any>(
                (sync?.base.conversations ?? []).map((c: any) => [c.id, c]),
              );
              const changed = store.order.filter(
                (id) => !held.has(id) || canonical(held.get(id)) !== canonical(store.chats.get(id)),
              );
              return [...changed, ...[...held.keys()].filter((id) => !store.chats.has(id))];
            }
            case 'save_sync_state':
              // The checkpoint's chats must come whole: its file is what a sync merges against.
              sync = w.studioCheckpoint(sync, args);
              w.saves.sync++;
              await keep();
              return;
            case 'relay_resume':
              return origin;
            case 'relay_request':
              return w.relayBridge(args.method, args.path, args.body);
            case 'desktop_notification_settings':
              return { enabled: true, sound: true };
            case 'plugin:window|is_maximized':
              return false;
            case 'plugin:event|listen':
              return 0;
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
            case 'run_agent': {
              const channel = args.onEvent.id;
              let index = 0;
              const emit = (message: unknown) =>
                callbacks.get(channel)?.({
                  message: { events: [message], seq: index + 1 },
                  index: index++,
                });
              emit({ kind: 'activity', text: 'Working' });
              w.emitEvent = emit;
              return new Promise((resolve) => (w.finishReply = () => resolve('complete')));
            }
            case 'cancel_run':
              return;
            case 'generate_title':
              throw new Error('Synthetic title unavailable');
          }
        },
      };
    },
    { installation, origin },
  );
  const read = async (environment = installation.id) => {
    const response = await fetch(`${origin}/v1/state`, {
      headers: { authorization: `Bearer ${token}`, 'x-environment-id': environment },
    });
    return (await response.json()) as { revision: number; workspace: { conversations: Chat[] } };
  };
  return {
    requests,
    workspace,
    /** The chats as the relay holds them. */
    relayChats: async () => (await read()).workspace.conversations,
    /** The chats as this computer's files hold them. */
    files: () =>
      page.evaluate(() => {
        const { order, chats } = (window as any).store;
        return order.map((id: string) => chats.get(id)) as Chat[];
      }),
    /** The chats of the sync checkpoint's file. */
    checkpoint: () =>
      page.evaluate(() => ((window as any).checkpoint()?.base.conversations ?? []) as Chat[]),
    /** Another computer changes the named chat. */
    async changeElsewhere(title: string, change: (chat: Chat) => void) {
      const state = await read(other);
      const chat = state.workspace.conversations.find((c) => c.title === title)!;
      change(chat);
      const response = await fetch(`${origin}/v1/state/patch`, {
        method: 'POST',
        headers: {
          authorization: `Bearer ${token}`,
          'x-environment-id': other,
          'content-type': 'application/json',
        },
        body: JSON.stringify({ revision: state.revision, upsert: [chat] }),
      });
      if (response.status !== 200)
        throw new Error(`The other computer's patch got ${response.status}`);
    },
    async close() {
      relay.closeAllConnections();
      await new Promise<void>((resolve) => relay.close(() => resolve()));
      rmSync(directory, { recursive: true, force: true });
    },
  };
}

/** Waits until the first sync wrote its checkpoint and polls only ask for the relay's revision. */
async function settle(page: Page, requests: string[]) {
  await page.goto('/');
  await expect
    .poll(() => page.evaluate(() => (window as any).saves.sync), { timeout: 30_000 })
    .toBeGreaterThan(0);
  await expect
    .poll(() => requests.includes('GET v1/state/revision'), { timeout: 30_000 })
    .toBe(true);
}

test('a window that holds its chats light saves and syncs every reply’s work', async ({ page }) => {
  test.setTimeout(240_000);
  const host = await desktop(page);
  try {
    const recorded = work(host.workspace.conversations as Chat[]);
    expect(recorded).toBeGreaterThan(1_000);
    await settle(page, host.requests);
    const asked = await page.evaluate(() => (window as any).asked);
    // Every chat was read light, and this start put every chat in History, which saved each of
    // them: light, with its work put back from its file.
    expect(asked.light).toBe(24);
    const saves = await page.evaluate(() => (window as any).saves);
    expect(saves.restored).toBeGreaterThanOrEqual(24);
    expect(saves.refused).toBe(0);
    const files = await host.files();
    expect(files.every((chat) => chat.archived)).toBe(true);
    expect(work(files), 'Work in this computer’s files after the first save').toBe(recorded);
    // The relay and the checkpoint took every chat whole.
    expect(work(await host.relayChats()), 'Work on the relay').toBe(recorded);
    expect(work(await host.checkpoint()), 'Work in the sync checkpoint').toBe(recorded);
    expect(host.requests.filter((r) => r.endsWith(' v1/state'))).toEqual([]);

    // A chat is read whole when it is shown, and only then.
    const whole = async () => (await page.evaluate(() => (window as any).asked.whole)) as string[];
    const opened = files.find((chat) => chat.title === 'Saved chat 3')!;
    const reads = async () => (await whole()).filter((id) => id === opened.id).length;
    // The first sync, which had no checkpoint, read each chat whole once to compare it.
    const compared = await reads();
    await page.getByRole('tab', { name: /^History/ }).click();
    await page.locator('.conversation-item', { hasText: 'Saved chat 3' }).click();
    await expect.poll(reads).toBe(compared + 1);
    const history = page.locator('summary', { hasText: 'Work history' }).first();
    await expect(history).toBeVisible();
    await history.click();
    await expect(page.getByText('Checking module 0.').first()).toBeVisible();

    // Another computer renames a chat nobody has open here: it arrives, is saved, and keeps
    // its work in its file, the checkpoint and the relay.
    await host.changeElsewhere('Saved chat 9', (chat) => (chat.title = 'Renamed elsewhere'));
    await expect(page.locator('.conversation-item', { hasText: 'Renamed elsewhere' })).toBeVisible({
      timeout: 20_000,
    });
    await expect
      .poll(async () => (await host.files()).some((chat) => chat.title === 'Renamed elsewhere'))
      .toBe(true);
    await expect
      .poll(async () => (await host.checkpoint()).some((c) => c.title === 'Renamed elsewhere'), {
        timeout: 20_000,
      })
      .toBe(true);
    expect(work(await host.files())).toBe(recorded);
    expect(work(await host.checkpoint())).toBe(recorded);

    // Moving a chat this window holds light to Active and back changes it here: it is saved
    // and published with the work its file keeps.
    const sentBefore = (await page.evaluate(() => (window as any).saves.sent.length)) as number;
    const row = page.locator('.conversation-item', { hasText: 'Saved chat 5' });
    await row.click();
    await page.getByLabel('Message', { exact: true }).fill('Continue with module 9');
    await page.getByLabel('Message', { exact: true }).press('Enter');
    await expect.poll(() => page.evaluate(() => typeof (window as any).emitEvent)).toBe('function');
    await page.evaluate(() => {
      const w = window as any;
      const call = {
        id: 'claude:new-call',
        category: 'tool',
        name: 'Run command',
        commandRun: true,
      };
      w.emitEvent({
        kind: 'tool',
        tool: { ...call, revision: 1, status: 'running', command: 'npm test' },
      });
      w.emitEvent({
        kind: 'tool',
        tool: { ...call, revision: 2, status: 'complete', command: 'npm test' },
      });
      w.emitEvent({ kind: 'text', text: 'Module 9 is done.' });
      w.finishReply();
    });
    await expect(page.getByText('Module 9 is done.')).toBeVisible();
    const replied = (chats: Chat[]) => chats.find((chat) => chat.title === 'Saved chat 5')!;
    const answered = (chats: Chat[]) =>
      JSON.stringify(replied(chats).messages.at(-1)).includes('Module 9 is done.') &&
      replied(chats).messages.at(-1).status === 'complete';
    await expect.poll(async () => answered(await host.files()), { timeout: 20_000 }).toBe(true);
    await expect
      .poll(async () => answered(await host.relayChats()), { timeout: 30_000 })
      .toBe(true);
    // The new reply recorded its notes and its call beside everything recorded before.
    const added = work([replied(await host.files())]) - work([replied(files)]);
    expect(added).toBeGreaterThan(0);
    expect(work(await host.files())).toBe(recorded + added);
    expect(work(await host.relayChats())).toBe(recorded + added);
    // Only that chat was saved since: no save sent another one.
    const sent = (await page.evaluate(() => (window as any).saves.sent)) as string[][];
    expect(new Set(sent.slice(sentBefore).flat())).toEqual(new Set([replied(files).id]));
    expect(await page.evaluate(() => (window as any).saves.refused)).toBe(0);

    // The chat left behind lets go of its work once it is saved; shown again, it reads it back.
    // Sending brought that chat back to Active, and the sidebar with it.
    await page.getByRole('tab', { name: /^History/ }).click();
    await page.locator('.conversation-item', { hasText: 'Renamed elsewhere' }).click();
    for (const title of [
      'Saved chat 11',
      'Saved chat 12',
      'Saved chat 13',
      'Saved chat 14',
      'Saved chat 15',
    ])
      await page.locator('.conversation-item', { hasText: title }).click();
    const shown = await reads();
    await page.locator('.conversation-item', { hasText: 'Saved chat 3' }).click();
    await expect.poll(reads).toBe(shown + 1);
    // Its Work history is open again, as the reader left it, with the work read back.
    await expect(page.getByText('Checking module 0.').first()).toBeVisible();
    expect(work(await host.files())).toBe(recorded + added);
    // The checkpoint is written again at most once a minute while replies move on: whenever it
    // is, it holds every chat whole, never the light copies the window's baseline is made of.
    await expect
      .poll(async () => work(await host.checkpoint()), { timeout: 90_000, intervals: [2_000] })
      .toBe(recorded + added);
  } finally {
    await host.close();
  }
});

test('a window that loads again asks the files what changed, and compares nothing else', async ({
  page,
}) => {
  test.setTimeout(120_000);
  const host = await desktop(page);
  try {
    const recorded = work(host.workspace.conversations as Chat[]);
    await settle(page, host.requests);
    // The first connection had no checkpoint to compare the files with.
    expect(await page.evaluate(() => (window as any).asked.unsynced)).toBe(0);
    host.requests.length = 0;
    await page.reload();
    await expect
      .poll(() => host.requests.filter((r) => r === 'POST v1/heartbeat').length, {
        timeout: 30_000,
      })
      .toBeGreaterThanOrEqual(2);
    const asked = await page.evaluate(() => (window as any).asked);
    // The files hold every chat as the relay does, so the first poll looked at none of them.
    expect(asked.light).toBe(24);
    expect(asked.unsynced).toBe(1);
    expect(asked.whole).toEqual([]);
    expect(asked.checkpoint).toEqual([]);
    expect(host.requests.filter((r) => r.startsWith('POST v1/state'))).toEqual([]);
    expect(host.requests.filter((r) => r.endsWith(' v1/state'))).toEqual([]);
    expect(work(await host.files())).toBe(recorded);
    expect(work(await host.relayChats())).toBe(recorded);
  } finally {
    await host.close();
  }
});

test('what a reply showed on the way waits for its work, which its chat reads as it opens', async ({
  page,
}) => {
  test.setTimeout(120_000);
  const host = await desktop(page);
  try {
    const chat = (host.workspace.conversations as Chat[]).find((c) => c.title === 'Saved chat 9')!;
    const reply = chat.messages.at(-1);
    const sent = (id: string) => ({
      id,
      revision: 1,
      runId: reply.runId,
      toolId: `toolu_${id}`,
      caption: `Sent as ${id}`,
      files: [{ index: 0, name: `${id}.png`, mediaType: 'image/png', bytes: 90, width: 8, height: 6 }],
    });
    const call = (id: string) => ({
      type: 'activity',
      text: 'Using send_files',
      tool: {
        id: `claude:toolu_${id}`,
        revision: 1,
        category: 'tool',
        name: 'mcp__agent_studio__send_files',
        status: 'complete',
        facts: [],
        sources: [],
        agents: [],
      },
    });
    reply.sentFiles = [sent('sketch'), sent('final')];
    reply.blocks.at(-1).text = 'Both are done.\n\n<!-- files:final -->';
    reply.blocks = [call('sketch'), ...reply.blocks.slice(0, -1), call('final'), reply.blocks.at(-1)];
    await settle(page, host.requests);
    const shown = (id: string) => page.getByText(`Sent as ${id}`, { exact: true });
    const history = page.locator('summary', { hasText: 'Work history' });
    await page.evaluate(() => {
      const w = window as any;
      w.arrival = new Promise((done) => (w.arrive = done));
    });
    await page.getByRole('tab', { name: /^History/ }).click();
    await page.locator('.conversation-item', { hasText: 'Saved chat 9' }).click();
    await expect(shown('final')).toBeVisible();
    await expect(shown('sketch')).toHaveCount(0);
    await expect(history).toHaveCount(0);
    await page.evaluate(() => (window as any).arrive());
    await expect(history).toHaveCount(1);
    await expect(shown('sketch')).toHaveCount(0);
    await history.click();
    await expect(shown('sketch')).toBeVisible();
    await expect(shown('final')).toHaveCount(1);
  } finally {
    await host.close();
  }
});
