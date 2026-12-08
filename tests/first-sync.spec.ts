import { test, expect, type Page } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createRelay } from '../relay/server';
import { mockAppCalls } from './desktop-helper';

// A computer that pairs with a workspace for the first time reads all of it. It asked for that in
// one answer, which failed above 512 MB, so with 920 MB of chats no new computer could sync
// (2026-12-07). It now reads a part with each poll, the newest chats first, and goes on where it
// stopped.
const token = 'synthetic-first-sync-relay-pairing-key';
const here = {
  id: '11111111-1111-4111-8111-111111111111',
  computerId: '22222222-2222-4222-8222-222222222222',
  name: 'New computer',
  platform: 'windows' as const,
};
const there = {
  id: '33333333-3333-4333-8333-333333333333',
  computerId: '44444444-4444-4444-8444-444444444444',
};
const count = 130;
const chatId = (n: number) => `88888888-8888-4888-8888-${n.toString(16).padStart(12, '0')}`;

function seed() {
  const at = new Date(Date.now() - 3_600_000).toISOString();
  const account = { id: crypto.randomUUID(), name: 'Claude', provider: 'claude', purpose: 'work' };
  const connection = {
    id: crypto.randomUUID(),
    environmentId: there.id,
    accountId: account.id,
    profile: 'existing',
  };
  const settings = {
    provider: 'claude',
    model: 'opus',
    reasoning: 'high',
    instructions: '',
    connectionId: connection.id,
  };
  return {
    fleet: {
      computers: [{ id: there.computerId, name: 'First computer' }],
      environments: [
        {
          id: there.id,
          computerId: there.computerId,
          name: 'First computer',
          platform: 'windows',
        },
      ],
      accounts: [account],
      connections: [connection],
    },
    conversations: Array.from({ length: count }, (_, n) => ({
      id: chatId(n),
      location: { computerId: there.computerId, environmentId: there.id, path: 'D:\\Project' },
      settings,
      title: `Chat ${n}`,
      titleStatus: 'generated',
      createdAt: at,
      updatedAt: at,
      messages: [
        {
          id: crypto.randomUUID(),
          role: 'user',
          blocks: [{ type: 'markdown', text: `Question ${n}. ${'Background. '.repeat(100)}` }],
          status: 'complete',
          createdAt: at,
        },
        {
          id: crypto.randomUUID(),
          role: 'assistant',
          runId: crypto.randomUUID(),
          blocks: [{ type: 'markdown', text: `Answer ${n}.` }],
          status: 'complete',
          createdAt: at,
          settings,
        },
      ],
    })),
  };
}

/** A computer that has never synced, beside a relay that answers with some 30 chats at a time. */
async function newComputer(page: Page) {
  const directory = mkdtempSync(join(tmpdir(), 'agent-studio-first-sync-'));
  const relay = createRelay({ token, directory, limits: { answer: 60_000 } });
  await new Promise<void>((resolve) => relay.listen(0, '127.0.0.1', resolve));
  const origin = `http://127.0.0.1:${(relay.address() as { port: number }).port}`;
  const request = (environment: string, method: string, path: string, body?: unknown) =>
    fetch(`${origin}/${path}`, {
      method,
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': environment,
        'x-studio-images': '1',
        'content-type': 'application/json',
      },
      body: body == null ? undefined : JSON.stringify(body),
    });
  // Chat by chat, so each is newer than the one before.
  const { conversations, ...meta } = seed();
  for (let n = 0; n < count; n++) {
    const body = { revision: n, upsert: [conversations[n]], ...(n ? {} : { meta }) };
    expect((await request(there.id, 'POST', 'v1/state/patch', body)).status).toBe(200);
  }
  const requests: string[] = [];
  // The chats each answer brought.
  const brought: string[][] = [];
  // Requests for chats wait until the test has the relay answer them.
  let waiting: (() => void)[] = [];
  let answers = 0;
  const proceed = () => {
    for (; answers && waiting.length; answers--) waiting.shift()!();
  };
  const state = { saved: undefined as any, sync: null as unknown, url: null as string | null };
  let alerts = 0;
  await page.exposeFunction('relayBridge', async (method: string, path: string, body?: any) => {
    requests.push(`${method} ${path}`);
    if (path === 'v1/state/chats')
      await new Promise<void>((resolve) => {
        waiting.push(resolve);
        proceed();
      });
    const response = await request(here.id, method, path, body);
    const answer = { status: response.status, body: await response.json() };
    if (path === 'v1/state/chats') brought.push(answer.body.chats.map((c: any) => c.id));
    return answer;
  });
  await page.exposeFunction('alerted', () => alerts++);
  await page.exposeFunction('stored', (name: keyof typeof state, value?: any) => {
    if (value !== undefined) state[name] = value;
    return state[name];
  });
  await mockAppCalls(page);
  await page.addInitScript(
    ({ here }) => {
      if (window.top !== window) return;
      const w = window as any;
      w.isTauri = true;
      w.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: 'main' } },
        transformCallback: () => 0,
        unregisterCallback() {},
        async invoke(command: string, args: any) {
          args = w.studioCallArguments(command, args);
          switch (command) {
            case 'get_installation':
              return here;
            case 'load_workspace':
              return (await w.stored('saved')) ?? null;
            case 'save_workspace':
              await w.stored('saved', args.workspace);
              return;
            case 'save_workspace_patch': {
              const saved = await w.stored('saved');
              const kept = new Map((saved?.conversations ?? []).map((c: any) => [c.id, c]));
              const sent = new Map(args.upsert.map((c: any) => [c.id, c]));
              const conversations = args.order.map((id: string) => sent.get(id) ?? kept.get(id));
              if (conversations.some((c: unknown) => !c))
                throw new Error('The whole workspace is needed to save this change.');
              await w.stored('saved', { ...args.index, conversations });
              return;
            }
            case 'load_sync_state':
              return w.stored('sync');
            case 'save_sync_state':
              await w.stored('sync', w.studioCheckpoint(await w.stored('sync'), args));
              return;
            case 'relay_connect':
              await w.stored('url', args.url);
              return;
            case 'relay_resume':
              return w.stored('url');
            case 'relay_request':
              return w.relayBridge(args.method, args.path, args.body);
            case 'desktop_notification':
              await w.alerted();
              return;
            case 'desktop_notification_settings':
              return { enabled: true, sound: true };
            case 'plugin:window|is_maximized':
              return false;
            case 'plugin:event|listen':
              return 0;
            case 'detect_connection':
            case 'detect_environment_login':
              return {
                id: args.provider,
                installed: false,
                auth: 'unknown',
                version: null,
                detail: 'Not installed',
                location: 'Windows',
              };
            case 'live_account_updates':
            case 'background_work':
            case 'detect_providers':
            case 'inspect_environment_clis':
              return [];
            case 'discover_wsl':
              return { distributions: [], warning: null };
            case 'list_models':
              return { claude: [], codex: [], gemini: [] };
          }
        },
      };
    },
    { here },
  );
  return {
    origin,
    state,
    requests,
    brought,
    /** Lets the relay answer this many more requests for chats. */
    answer(more: number) {
      answers += more;
      proceed();
    },
    /** The window loads again while it waits for an answer. */
    async reload() {
      await expect.poll(() => waiting.length).toBe(1);
      waiting = [];
      await page.reload();
    },
    alerts: () => alerts,
    async relayChats() {
      const { chats } = (await (await request(there.id, 'GET', 'v1/state/manifest')).json()) as any;
      return Object.keys(chats);
    },
    async close() {
      relay.closeAllConnections();
      await new Promise<void>((resolve) => relay.close(() => resolve()));
      rmSync(directory, { recursive: true, force: true });
    },
  };
}

test('a new computer takes in a workspace in parts, the newest chats first', async ({ page }) => {
  const f = await newComputer(page);
  try {
    await page.goto('/');
    await page.getByRole('button', { name: 'Connections', exact: true }).click();
    await page.getByRole('button', { name: 'Set up sync', exact: true }).click();
    await page.getByLabel('Relay URL', { exact: true }).fill(f.origin);
    await page.getByLabel('Relay pairing key', { exact: true }).fill(token);
    await page.getByRole('button', { name: 'Pair & sync', exact: true }).click();
    // The settings come first, so this computer is paired before any chat arrives.
    const state = page.locator('.fleet-relay');
    await expect(state.locator('.connection-badge')).toHaveText('Paired');
    await expect(state.getByText(`Syncing, ${count} chats left`)).toBeVisible();
    await expect(page.getByText('First computer').first()).toBeVisible();
    // Then a part with each answer.
    const left = async () => {
      const shown = await state.getByText(/^Syncing, \d+ chats? left$/).innerText();
      return Number(/\d+/.exec(shown)![0]);
    };
    f.answer(1);
    await expect.poll(left).toBeLessThan(count);
    const first = f.brought[0];
    expect(first.length).toBeGreaterThan(10);
    expect(first).toEqual(first.map((_, i) => chatId(count - 1 - i)));
    expect(await left()).toBe(count - first.length);
    const rows = page.locator('.conversation-item');
    await expect(rows.filter({ hasText: `Chat ${count - 1}` })).toBeVisible();
    await expect(rows.filter({ hasText: /Chat 0$/ })).toHaveCount(0);
    expect(f.state.saved.conversations).toHaveLength(first.length);
    // The window loads again in the middle of it, and goes on from there.
    f.answer(1);
    await expect.poll(left).toBe(count - f.brought.flat().length);
    expect(f.brought).toHaveLength(2);
    await f.reload();
    f.answer(100);
    await page.getByRole('button', { name: 'Connections', exact: true }).click();
    await expect(state.getByText(/^Synced /)).toBeVisible({ timeout: 30_000 });
    // Each chat once, and all of them.
    const all = f.brought.flat();
    expect(all).toHaveLength(count);
    expect(new Set(all).size).toBe(count);
    expect(f.requests.filter((r) => / v1\/state$/.test(r))).toEqual([]);
    const ids = Array.from({ length: count }, (_, n) => chatId(n)).sort();
    expect(f.state.saved.conversations.map((c: { id: string }) => c.id).sort()).toEqual(ids);
    expect((await f.relayChats()).sort()).toEqual(ids);
    // They are history: no alert, and none to read.
    expect(f.alerts()).toBe(0);
    await expect(page.locator('.conversation-finished')).toHaveCount(0);
  } finally {
    await f.close();
  }
});
