import { test, expect, type Page } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { mockHostBackground } from './background-helper';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { signInPwa } from './pwa-helper';
import { atWork, stands, yours } from './row-helper';

// A chat whose Claude Monitor still runs has not finished though its reply completed (requested
// 2026-12-08): no alert or chime, no green dot, and no place in the pending counts until the
// Monitor's work is over, the turns its agent takes about it included.

const desktopId = '11111111-1111-4111-8111-111111111111';
const row = (page: Page, title: string) =>
  page.locator('.conversation-item').filter({ hasText: title });
const dot = (page: Page, title: string) => row(page, title).locator('.conversation-finished');
const pulse = (page: Page, title: string) => row(page, title).locator('.conversation-monitoring');
const pending = (page: Page, count: number) =>
  page.getByRole('status', { name: `${count} pending chats`, exact: true });
const notices = (page: Page): Promise<{ kind: string; title: string; body: string }[]> =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-notices') ?? '[]'));
const iconCount = (page: Page) =>
  page.evaluate(() => Number(localStorage.getItem('test-badge-count')));
type Run = { runId: string; conversationId: string };
const heldRuns = (page: Page): Promise<Run[]> =>
  page.evaluate(() =>
    Object.entries((window as any).capabilityRuns ?? {}).map(([runId, run]: [string, any]) => ({
      runId,
      conversationId: run.conversationId as string,
    })),
  );
/** Sends a message in the composer's chat and returns its run, held until the test ends it. */
async function send(page: Page, text: string): Promise<Run> {
  const before = (await heldRuns(page)).map((run) => run.runId);
  await page.getByRole('textbox', { name: 'Message', exact: true }).fill(text);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect.poll(async () => (await heldRuns(page)).length).toBe(before.length + 1);
  return (await heldRuns(page)).find((run) => !before.includes(run.runId))!;
}
const finish = (page: Page, run: Run, text: string, status = 'complete') =>
  page.evaluate(
    ({ run, text, status }) => {
      const held = (window as any).capabilityRuns[run.runId];
      held.emit({ kind: 'text', text });
      held.finish(status);
    },
    { run, text, status },
  );
/** The app's list of what a chat's CLI still runs, as it sends it on every change. */
const host = (page: Page, run: Run, monitors: string[], monitored: boolean) =>
  page.evaluate((payload) => (window as any).hostBackground(payload), {
    kind: 'snapshot',
    conversationId: run.conversationId,
    monitored,
    runs: monitors.map((label) => ({
      id: `claude:${label}`,
      runId: run.runId,
      kind: 'monitor',
      label,
      elapsedMs: 1000,
    })),
  });
const newChat = async (page: Page) => {
  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  await chooseTestFolder(page);
};

test('a chat finishes once its monitor’s work is over, not when its reply ends', async ({
  page,
}, testInfo) => {
  await mockDesktop(page, 'capabilities');
  await mockHostBackground(page);
  await page.goto('/');
  await chooseTestFolder(page);
  const watching = await send(page, 'Watch the checks');
  await host(page, watching, ['CI checks'], true);
  await newChat(page);
  const other = await send(page, 'Another task');

  // Its reply completes while the reader is in another chat, and the Monitor goes on.
  await finish(page, watching, 'The PR is up. I watch its checks.');
  await expect(pulse(page, 'Watch the checks')).toBeVisible();
  await expect(row(page, 'Watch the checks')).toHaveAccessibleName(
    /^Watch the checks, monitor still running/,
  );
  await expect(dot(page, 'Watch the checks')).toHaveCount(0);
  await expect(page.locator('.pending-chat-count')).toHaveCount(0);
  await page.screenshot({ path: testInfo.outputPath('watching.png') });
  // Reading the reply meanwhile is not reading how the chat ends.
  await row(page, 'Watch the checks').click();
  await expect(page.getByText('The PR is up. I watch its checks.')).toBeVisible();
  await row(page, 'Another task').click();

  // The Monitor expires, and the turn its agent takes about that arms it again.
  await host(page, watching, [], true);
  await expect(row(page, 'Watch the checks')).toHaveAccessibleName(
    /^Watch the checks, acting on its monitor/,
  );
  await expect(pulse(page, 'Watch the checks')).toBeVisible();
  await host(page, watching, ['CI checks', 'Deploy'], true);
  await expect(row(page, 'Watch the checks')).toHaveAccessibleName(
    /^Watch the checks, 2 monitors still running/,
  );
  await host(page, watching, [], true);
  await expect(row(page, 'Watch the checks')).toHaveAccessibleName(/acting on its monitor/);
  // A finished chat beside it shows what it would look like, and is the only one counted.
  await newChat(page);
  await finish(page, other, 'The other task is done.');
  await expect(dot(page, 'Another task')).toBeVisible();
  await expect(pending(page, 1)).toHaveCount(1);
  await expect.poll(() => iconCount(page)).toBe(1);
  await expect
    .poll(async () => (await notices(page)).map((n) => n.title))
    .toEqual(['Another task']);
  await expect(dot(page, 'Watch the checks')).toHaveCount(0);

  // Its work is over: the chat finishes now, told once.
  await host(page, watching, [], false);
  await expect(dot(page, 'Watch the checks')).toBeVisible();
  await expect(pulse(page, 'Watch the checks')).toHaveCount(0);
  await expect(pending(page, 2)).toHaveCount(1);
  await expect.poll(() => iconCount(page)).toBe(2);
  await expect
    .poll(async () => (await notices(page)).slice(1))
    .toEqual([
      expect.objectContaining({
        kind: 'complete',
        conversationId: watching.conversationId,
        title: 'Watch the checks',
        body: 'The PR is up. I watch its checks.',
      }),
    ]);
  await page.screenshot({ path: testInfo.outputPath('finished.png') });
  // A Monitor its agent arms after that takes it out of the counts again, with no second alert.
  await host(page, watching, ['CI checks'], true);
  await expect(pending(page, 1)).toHaveCount(1);
  await expect(dot(page, 'Watch the checks')).toHaveCount(0);
  await host(page, watching, [], false);
  await expect(pending(page, 2)).toHaveCount(1);
  await expect(dot(page, 'Watch the checks')).toBeVisible();
  await row(page, 'Watch the checks').click();
  await expect(dot(page, 'Watch the checks')).toHaveCount(0);
  expect(await notices(page)).toHaveLength(2);
});

test('a failed reply needs its reader whatever its monitor does, and a chat moved to History nobody', async ({
  page,
}) => {
  await mockDesktop(page, 'capabilities');
  await mockHostBackground(page);
  await page.goto('/');
  await chooseTestFolder(page);
  const failing = await send(page, 'Failing chat');
  await host(page, failing, ['CI checks'], true);
  await newChat(page);
  const stopping = await send(page, 'Stopped chat');
  await host(page, stopping, ['CI checks'], true);
  await newChat(page);
  const archived = await send(page, 'Chat put away');
  await host(page, archived, ['CI checks'], true);
  await newChat(page);
  await finish(page, failing, 'Working on it.', 'error');
  await expect(dot(page, 'Failing chat')).toBeVisible();
  await expect(pulse(page, 'Failing chat')).toBeVisible();
  await expect(pending(page, 1)).toHaveCount(1);
  await expect
    .poll(() => stands(row(page, 'Failing chat')))
    .toEqual({ ...yours, ground: '--danger-soft' });
  await expect.poll(async () => (await notices(page)).map((n) => n.kind)).toEqual(['error']);

  // One that was stopped says so at once; its chat goes on by its Monitor, so it does not wait yet.
  await finish(page, stopping, 'Stopped here.', 'cancelled');
  await expect
    .poll(async () => (await notices(page)).map((n) => n.kind))
    .toEqual(['error', 'cancelled']);
  await expect(pulse(page, 'Stopped chat')).toBeVisible();
  await expect(dot(page, 'Stopped chat')).toHaveCount(0);
  await expect(pending(page, 1)).toHaveCount(1);
  await expect.poll(() => stands(row(page, 'Stopped chat'))).toEqual(atWork);
  await host(page, stopping, [], false);
  await expect(dot(page, 'Stopped chat')).toBeVisible();
  await expect(pending(page, 2)).toHaveCount(1);

  // Moving a chat to History ends its CLI, and with it the Monitor: that is no news.
  await finish(page, archived, 'Watching.');
  await expect(pulse(page, 'Chat put away')).toBeVisible();
  await row(page, 'Chat put away').hover();
  await page.getByRole('button', { name: 'Move Chat put away to history', exact: true }).click();
  await expect(
    page.locator('#conversation-panel-active').getByText('Chat put away', { exact: true }),
  ).toHaveCount(0);
  await host(page, archived, [], false);
  await page.getByRole('tab', { name: /^History/ }).click();
  await expect(row(page, 'Chat put away')).toBeVisible();
  await expect(pulse(page, 'Chat put away')).toHaveCount(0);
  await expect(dot(page, 'Chat put away')).toHaveCount(0);
  await expect(pending(page, 2)).toHaveCount(1);
  expect((await notices(page)).map((n) => n.kind)).toEqual(['error', 'cancelled']);
});

/** A relay, the desktop window paired with it, and calls another computer makes to it. */
async function paired(page: Page, webDirectory?: string) {
  const directory = mkdtempSync(join(tmpdir(), 'studio-monitored-'));
  const token = 'synthetic-monitored-chats-relay-key';
  const relay = createRelay({ token, directory, webDirectory });
  await new Promise<void>((done) => relay.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(relay.address() as { port: number }).port}`;
  const call = async (environment: string, method: string, path: string, body?: unknown) => {
    const response = await fetch(`${url}/${path}`, {
      method,
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': environment,
        'content-type': 'application/json',
      },
      body: body == null ? undefined : JSON.stringify(body),
    });
    return { status: response.status, body: await response.json() };
  };
  const bridge = { afterHeartbeat: undefined as (() => Promise<void>) | undefined };
  await page.exposeFunction('relayBridge', async (method: string, path: string, body?: unknown) => {
    const answer = await call(desktopId, method, path, body);
    if (path === 'v1/heartbeat' && bridge.afterHeartbeat) {
      const act = bridge.afterHeartbeat;
      bridge.afterHeartbeat = undefined;
      await act();
    }
    return answer;
  });
  await mockDesktop(page, 'capabilities');
  await mockHostBackground(page);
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
  return {
    url,
    token,
    call,
    bridge,
    chats: async () =>
      (await call(desktopId, 'GET', 'v1/state')).body.workspace.conversations as any[],
    async close() {
      relay.closeAllConnections();
      await new Promise<void>((done) => relay.close(() => done()));
      rmSync(directory, { recursive: true, force: true });
    },
  };
}

test('a chat another computer runs finishes here when that computer says its monitor is done', async ({
  page,
}) => {
  test.setTimeout(90_000);
  const studio = await paired(page);
  const server = {
    id: '22222222-2222-4222-8222-222222222222',
    computer: '33333333-3333-4333-8333-333333333333',
    account: '44444444-4444-4444-8444-444444444444',
    connection: '55555555-5555-4555-8555-555555555555',
  };
  const heartbeat = async (monitoring: string[]) => {
    const { status } = await studio.call(server.id, 'POST', 'v1/heartbeat', {
      environmentId: server.id,
      connections: [],
      running: [],
      monitoring,
    });
    expect(status).toBe(200);
  };
  const patch = async (change: (state: any) => object) => {
    const state = (await studio.call(server.id, 'GET', 'v1/state')).body;
    const { status } = await studio.call(server.id, 'POST', 'v1/state/patch', {
      revision: state.revision,
      ...change(state.workspace),
    });
    expect(status).toBe(200);
  };
  const chatOf = (title: string, at = new Date().toISOString()) => {
    const settings = {
      provider: 'claude',
      model: 'opus',
      reasoning: '',
      instructions: '',
      connectionId: server.connection,
    };
    const message = (role: string, text: string, status: string) => ({
      id: crypto.randomUUID(),
      role,
      blocks: [{ type: 'markdown', text }],
      createdAt: at,
      status,
      ...(role === 'assistant' ? { runId: crypto.randomUUID(), settings } : {}),
    });
    return {
      id: crypto.randomUUID(),
      settings,
      title,
      titleStatus: 'generated',
      createdAt: at,
      updatedAt: at,
      messages: [
        message('user', title, 'complete'),
        message('assistant', `${title}: working.`, 'running'),
      ],
    };
  };
  try {
    await page.goto('/');
    await expect
      .poll(async () => (await studio.call(desktopId, 'GET', 'v1/state/revision')).body.revision, {
        timeout: 15_000,
      })
      .toBeGreaterThan(0);
    const watching = chatOf('Server logs');
    const plain = chatOf('Server cleanup');
    // It completed hours before this window opened, which is no news when a sync brings it.
    const overnight = chatOf(
      'Server overnight',
      new Date(Date.now() - 3 * 3_600_000).toISOString(),
    );
    overnight.messages[1].status = 'complete';
    await heartbeat([]);
    await patch((workspace) => ({
      meta: {
        ...(({ conversations: _, ...meta }) => meta)(workspace),
        fleet: {
          computers: [...workspace.fleet.computers, { id: server.computer, name: 'Server' }],
          environments: [
            ...workspace.fleet.environments,
            { id: server.id, computerId: server.computer, name: 'Server', platform: 'linux' },
          ],
          accounts: [
            ...workspace.fleet.accounts,
            { id: server.account, provider: 'claude', name: 'Server Claude', purpose: 'work' },
          ],
          connections: [
            ...workspace.fleet.connections,
            {
              id: server.connection,
              accountId: server.account,
              environmentId: server.id,
              profile: 'existing',
            },
          ],
        },
      },
      upsert: [watching, plain, overnight],
    }));
    await expect(row(page, 'Server logs').locator('.conversation-running')).toBeVisible({
      timeout: 15_000,
    });
    await expect(row(page, 'Server cleanup').locator('.conversation-running')).toBeVisible();
    await expect(pending(page, 1)).toHaveCount(1);
    expect(await notices(page)).toEqual([]);
    await expect(dot(page, 'Server overnight')).toHaveCount(0);

    // The server arms a Monitor and completes the reply right after this computer last heard from
    // the relay: the next poll brings the end of the reply before the word on its Monitor.
    const complete = (chat: typeof watching, text: string) => ({
      ...chat,
      messages: chat.messages.map((m) =>
        m.role === 'assistant'
          ? { ...m, status: 'complete', blocks: [{ type: 'markdown', text }] }
          : m,
      ),
    });
    let ended = false;
    studio.bridge.afterHeartbeat = async () => {
      await heartbeat([watching.id]);
      await patch(() => ({
        upsert: [complete(watching, 'I follow the logs.'), complete(plain, 'Cleaned up.')],
      }));
      ended = true;
    };
    await expect.poll(() => ended, { timeout: 15_000 }).toBe(true);
    await expect(dot(page, 'Server cleanup')).toBeVisible({ timeout: 15_000 });
    await expect
      .poll(async () => (await notices(page)).map((n) => n.title))
      .toEqual(['Server cleanup']);
    await expect(pulse(page, 'Server logs')).toBeVisible();
    await expect(row(page, 'Server logs')).toHaveAccessibleName(
      /^Server logs, monitor still running/,
    );
    await expect(dot(page, 'Server logs')).toHaveCount(0);
    await expect(pending(page, 2)).toHaveCount(1);
    await expect.poll(() => iconCount(page)).toBe(2);

    await heartbeat([]);
    await expect(dot(page, 'Server logs')).toBeVisible({ timeout: 15_000 });
    await expect(pulse(page, 'Server logs')).toHaveCount(0);
    await expect(dot(page, 'Server overnight')).toHaveCount(0);
    await expect(pending(page, 3)).toHaveCount(1);
    await expect
      .poll(async () => (await notices(page)).map((n) => `${n.title}: ${n.body}`))
      .toEqual(['Server cleanup: Cleaned up.', 'Server logs: I follow the logs.']);
  } finally {
    await studio.close();
  }
});

test('the phone shows a chat this computer’s monitor keeps at work, and its end', async ({
  page,
  browser,
}, testInfo) => {
  test.setTimeout(120_000);
  const studio = await paired(page, resolve('build'));
  const phoneContext = await browser.newContext({
    viewport: { width: 390, height: 844 },
    isMobile: true,
    hasTouch: true,
  });
  const monitoring = async () => {
    const peers = await studio.call(desktopId, 'POST', 'v1/heartbeat', {
      environmentId: crypto.randomUUID(),
      connections: [],
      running: [],
    });
    // Another computer's identity is refused: presence comes with one's own heartbeat only.
    expect(peers.status).toBe(403);
    const reader = crypto.randomUUID();
    const { body } = await studio.call(reader, 'POST', 'v1/heartbeat', {
      environmentId: reader,
      connections: [],
      running: [],
    });
    return body.find((p: any) => p.environmentId === desktopId)?.monitoring;
  };
  try {
    await page.goto('/');
    await chooseTestFolder(page);
    const watching = await send(page, 'Watch the release');
    await expect
      .poll(async () => (await studio.chats()).at(0)?.messages.at(-1)?.status, { timeout: 15_000 })
      .toBe('running');
    const phone = await phoneContext.newPage();
    await phone.goto(studio.url);
    await signInPwa(phone, studio.token);
    await phone.getByRole('button', { name: 'Open conversations', exact: true }).click();
    await expect(row(phone, 'Watch the release').locator('.conversation-running')).toBeVisible({
      timeout: 15_000,
    });

    // The relay hears of the Monitor at once, not with the next poll.
    expect(await monitoring()).toBeUndefined();
    await host(page, watching, ['Release checks'], true);
    await expect.poll(monitoring).toEqual([watching.conversationId]);
    await finish(page, watching, 'I watch the release.');
    await expect(pulse(phone, 'Watch the release')).toBeVisible({ timeout: 15_000 });
    await expect(row(phone, 'Watch the release')).toHaveAccessibleName(
      /^Watch the release, monitor still running/,
    );
    await expect(dot(phone, 'Watch the release')).toHaveCount(0);
    await expect(phone.locator('.pending-chat-count')).toHaveCount(0);
    await phone.screenshot({ path: testInfo.outputPath('phone-watching.png') });

    await host(page, watching, [], false);
    await expect(dot(phone, 'Watch the release')).toBeVisible({ timeout: 15_000 });
    await expect(pulse(phone, 'Watch the release')).toHaveCount(0);
    await expect(pending(phone, 1)).toHaveCount(1);
  } finally {
    await phoneContext.close();
    await studio.close();
  }
});
