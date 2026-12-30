import { test, expect, type Page } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { initialWorkspace, type Conversation, type Message } from '../src/lib/domain';
import { seedAndPairPwa } from './pwa-helper';

/** A phone and a computer on a relay of their own: `scene` makes the chats, and plays them out. */
async function staged(
  page: Page,
  scene: (stage: Awaited<ReturnType<typeof stands>>) => Promise<void>,
) {
  test.setTimeout(90_000);
  await page.setViewportSize({ width: 390, height: 844 });
  const stage = await stands(page);
  try {
    await scene(stage);
    expect(stage.errors).toEqual([]);
  } finally {
    await stage.ends();
  }
}
async function stands(page: Page) {
  const directory = mkdtempSync(join(tmpdir(), 'studio-after-stop-'));
  const token = 'synthetic-viewer-after-stop-owner-key';
  const relay = createRelay({ token, directory, webDirectory: resolve('build') });
  await new Promise<void>((done) => relay.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(relay.address() as { port: number }).port}`;
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  const workspace = initialWorkspace();
  const [computer, environment, account, connection] = Array.from({ length: 4 }, () =>
    crypto.randomUUID(),
  );
  // The computer the chats run on, as its app speaks with the relay.
  const host = async (method: string, path: string, body?: unknown) => {
    const asks = () =>
      fetch(`${url}/v1/${path}`, {
        method,
        headers: {
          authorization: `Bearer ${token}`,
          'x-environment-id': environment,
          'content-type': 'application/json',
        },
        body: body == null ? undefined : JSON.stringify(body),
      });
    // The relay ends a connection that rested for five seconds, at times just as it is used again.
    const response = await asks().catch(asks);
    return { status: response.status, body: await response.json() };
  };
  const beat = () =>
    host('POST', 'heartbeat', {
      environmentId: environment,
      features: ['signIn'],
      queues: true,
      connections: [
        { connectionId: connection, installed: true, auth: 'ready', detail: '', version: '2.1.0' },
      ],
      running,
    });
  let running: { runId: string; conversationId: string }[] = [];
  // The relay hands over all that waits at once, what the page asks of the models among them.
  const asked = async () => {
    for (;;) {
      const jobs = (await host('GET', 'jobs')).body as { id: string; method: string; args: any }[];
      const job = jobs.find(({ method }) => method === 'goOn');
      if (job) return job;
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
  };
  const answers = (job: { id: string }, result: unknown) =>
    host('PUT', `jobs/${job.id}`, { status: 'complete', events: [], result });
  let alive: ReturnType<typeof setInterval> | undefined;
  workspace.fleet.computers.push({ id: computer, name: 'Studio PC' });
  workspace.fleet.environments.push({
    id: environment,
    computerId: computer,
    name: 'Windows',
    platform: 'windows',
  });
  workspace.fleet.accounts.push({
    id: account,
    name: 'Work Claude',
    provider: 'claude',
    purpose: 'personal',
  });
  workspace.fleet.connections.push({
    id: connection,
    environmentId: environment,
    accountId: account,
    profile: 'isolated',
  });
  const settings = {
    connectionId: connection,
    provider: 'claude' as const,
    model: 'opus',
    reasoning: 'max' as const,
    instructions: '',
  };
  const at = new Date(Date.now() - 60_000).toISOString();
  /** What a stop leaves of a reply. */
  const cut: Partial<Message> = {
    status: 'cancelled',
    error: 'This response was interrupted when the app closed.',
    cutOff: { at, by: 'computer' },
  };
  const chat = (title: string, more: Partial<Message> = {}): Conversation => ({
    id: crypto.randomUUID(),
    title,
    titleStatus: 'generated',
    settings,
    location: { computerId: computer, environmentId: environment, path: 'D:\\Projects\\Map' },
    createdAt: at,
    updatedAt: at,
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'user',
        status: 'complete',
        createdAt: at,
        blocks: [{ type: 'markdown', text: title }],
      },
      {
        id: crypto.randomUUID(),
        role: 'assistant',
        status: 'running',
        createdAt: at,
        runId: crypto.randomUUID(),
        settings,
        blocks: [
          { type: 'activity', text: 'The tests come next.', progress: { id: 'p1', revision: 1 } },
          {
            type: 'activity',
            text: '',
            tool: {
              id: 'call',
              revision: 1,
              category: 'tool',
              status: 'running',
              name: 'Bash',
              command: 'npm test',
              facts: [],
              sources: [],
              agents: [],
            },
          },
        ],
        ...more,
      },
    ],
  });
  /** The computer changes its chats, which the phone hears of with its next sync. */
  const changes = async (change: (chats: Conversation[]) => void) => {
    const { revision, workspace } = (await host('GET', 'state')).body;
    change(workspace.conversations);
    expect((await host('PUT', 'state', { revision, workspace })).status).toBe(200);
  };
  /** The phone opens on these chats, those of them that reply at work on the computer. */
  const opens = async (...chats: Conversation[]) => {
    workspace.conversations.push(...chats);
    running = chats
      .filter((c) => c.messages.at(-1)!.status === 'running')
      .map((c) => ({ runId: c.messages.at(-1)!.runId!, conversationId: c.id }));
    await seedAndPairPwa(page, url, token, workspace);
    await beat();
    alive = setInterval(() => void beat(), 2_000);
  };
  return {
    errors,
    host,
    asked,
    answers,
    changes,
    chat,
    cut,
    opens,
    at,
    connection,
    settings,
    open: page.getByRole('button', { name: 'Open conversations', exact: true }),
    row: (title: string) => page.locator('.conversation-item', { hasText: title }),
    /** The computer turns off, or is on again with nothing at work. */
    power: (on: boolean) => {
      clearInterval(alive);
      running = [];
      if (on) alive = setInterval(() => void beat(), 2_000);
    },
    ends: async () => {
      clearInterval(alive);
      relay.closeAllConnections();
      await new Promise<void>((done) => relay.close(() => done()));
      rmSync(directory, { recursive: true, force: true });
    },
  };
}

// Chats a restart of the computer cut off, on the phone (asked for on 2026-12-28): each waits for its
// user there too, who has it go on through the app of its computer, alone or with the others, or with
// the answer to what it had asked.
test('the Viewer has chats a restart cut off go on through their computer', async ({
  page,
}, testInfo) => {
  await staged(page, async (stage) => {
    const { asked, answers: ends, changes, chat, cut, opens, at, connection, settings } = stage;
    const { open, row } = stage;
    const moves = chat('Move the store', cut);
    const names = chat('Name the store', cut);
    const question = (id: string, question: string, options: string[]) => ({
      id: crypto.randomUUID(),
      revision: 1,
      status: 'pending' as const,
      nonblocking: true,
      questions: [
        {
          id,
          header: 'Store',
          question,
          multiSelect: false,
          options: options.map((label) => ({ label, description: '' })),
        },
      ],
    });
    const asks = chat('Pick a store', {
      ...cut,
      questions: [
        question('where', 'Where does it keep them?', ['Disk', 'Memory']),
        question('often', 'How often does it save?', ['Hourly', 'Daily']),
      ],
    });
    await opens(moves, names, asks);
    await open.click();
    await expect(row('Move the store')).toHaveAccessibleName('Move the store, cut off');
    await expect(row('Move the store').locator('.conversation-cut')).toBeVisible();
    await expect(row('Pick a store').locator('.conversation-waiting')).toBeVisible();
    // Each needs its user, as a question does, and none of them ended with something new.
    for (const title of ['Move the store', 'Name the store', 'Pick a store'])
      await expect(row(title).locator('..')).toHaveClass(/is-asks is-new/);
    await expect(page.locator('.conversation-finished')).toHaveCount(0);
    await page.screenshot({ path: testInfo.outputPath('rows.png') });

    await row('Move the store').click();
    const reply = page.locator(`[data-message-id="${moves.messages[1].id}"]`);
    const card = reply.locator('.usage-limit');
    await expect(card).toContainText('Cut off as the computer restarted');
    const clock = await page.evaluate(
      (at) => new Date(at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }),
      at,
    );
    await expect(card).toContainText(`${clock}, running npm test`);
    await expect(reply.getByRole('button', { name: 'Retry' })).toHaveCount(0);
    // Nobody stopped it.
    await expect(reply).not.toContainText(/interrupted|stopped/i);
    // The one that asks goes on with its answer, so two go on with one press.
    await expect(card.getByRole('button', { name: 'Continue all 2 chats' })).toHaveText('All 2');
    await page.screenshot({ path: testInfo.outputPath('card.png') });

    const go = card.getByRole('button', { name: 'Continue', exact: true });
    await go.click();
    await expect(go).toBeDisabled();
    const went = await asked();
    // From the reply it shows here, whatever became of the chat since, and as the phone has it set.
    const chats = [{ chat: moves.id, reply: moves.messages[1].id, settings: moves.settings }];
    expect(went.args).toEqual({ connectionId: connection, chats });
    // Its computer sent the message, and the chat comes with its next sync.
    const later = new Date().toISOString();
    await changes((chats) =>
      chats
        .find((c) => c.id === moves.id)!
        .messages.push(
          {
            id: crypto.randomUUID(),
            role: 'user',
            status: 'complete',
            createdAt: later,
            afterStop: { by: 'computer' },
            blocks: [
              { type: 'markdown', text: 'The computer stopped. Go on from where you stopped.' },
            ],
          },
          {
            id: crypto.randomUUID(),
            role: 'assistant',
            status: 'complete',
            createdAt: later,
            runId: crypto.randomUUID(),
            settings,
            blocks: [{ type: 'markdown', text: 'The store is moved.' }],
          },
        ),
    );
    await ends(went, []);
    await expect(page.getByText('Went on after the restart')).toBeVisible();
    await expect(page.getByText('The store is moved.')).toBeVisible();
    // One line says it, and what the agent was told is none of its reader's.
    await expect(page.getByText('Go on from where you stopped.')).toHaveCount(0);
    await expect(card).toHaveCount(0);
    await expect(reply).not.toContainText('Cut off');
    await page.screenshot({ path: testInfo.outputPath('went-on.png') });

    // What a chat had asked is answered, and it goes on with that. One that cannot says why.
    await open.click();
    await row('Pick a store').click();
    const forms = page.getByRole('region', { name: 'Agent questions' });
    const [where, often] = ['Where does it keep them?', 'How often does it save?'].map((hasText) =>
      forms.filter({ hasText }),
    );
    await expect(page.locator('.usage-limit')).toHaveCount(0);
    const answers = async (at: number, form: typeof where, value: string) => {
      await form.getByText(value).click();
      await form.getByRole('button', { name: 'Send answers' }).click();
      const job = await asked();
      const { id: requestId, questions } = asks.messages[1].questions![at];
      const answer = {
        requestId,
        answers: [{ id: questions[0].id, values: [value] }],
        skipped: false,
      };
      const reply = asks.messages[1].id;
      const goes = { chat: asks.id, reply, settings: asks.settings, answer };
      expect(job.args.chats).toEqual([goes]);
      return { job, answer };
    };
    // Its computer keeps the first answer, and the chat waits for the other, which can be given at once.
    const first = await answers(0, where, 'Memory');
    await ends(first.job, []);
    await expect(where).toHaveCount(0);
    await changes((chats) => {
      const [asked] = chats.find((c) => c.id === asks.id)!.messages[1].questions!;
      Object.assign(asked, { status: 'answered', revision: 3, response: first.answer });
    });
    const second = await answers(1, often, 'Daily');
    await ends(second.job, [{ chat: asks.id, error: 'Sign in first.' }]);
    await expect(often.getByText('Sign in first.')).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath('question.png') });
  });
});

// The phone had it open as the computer went away, and saw its reply run last (2026-12-29: it showed the
// reply as running from then on, and told the computer so).
test('a chat open on the phone as its computer restarts waits for its user there', async ({
  page,
}) => {
  await staged(
    page,
    async ({ asked, answers, changes, chat, cut, opens, power, host, row, open }) => {
      const moves = chat('Move the store');
      await opens(moves);
      await open.click();
      await row('Move the store').click();
      const reply = page.locator(`[data-message-id="${moves.messages[1].id}"]`);
      await expect(reply).toContainText('The tests come next.');
      await expect(page.getByRole('button', { name: 'Stop', exact: false }).first()).toBeVisible();
      power(false);
      await changes((chats) => Object.assign(chats[0].messages[1], cut));
      power(true);
      const card = reply.locator('.usage-limit');
      await expect(card).toContainText('Cut off as the computer restarted');
      // Nor does the phone tell the computer otherwise with what it syncs after.
      await page.waitForTimeout(6_000);
      const [kept] = (await host('GET', 'state')).body.workspace.conversations as Conversation[];
      expect(kept.messages[1]).toMatchObject(cut);
      await card.getByRole('button', { name: 'Continue', exact: true }).click();
      const went = await asked();
      const goes = { chat: moves.id, reply: moves.messages[1].id, settings: moves.settings };
      expect(went.args.chats).toEqual([goes]);
      await answers(went, []);
    },
  );
});
