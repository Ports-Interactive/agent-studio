import { test, expect, type Page } from '@playwright/test';
import { called, desktop, loading, memoryWorkflows } from './app-helper';
import { installation } from './large-workspace';

// A desktop whose app runs the workflows itself (src-tauri/core/src/workflows/supervisor.rs,
// docs/RUST-MIGRATION.md, ticket 7): the window reads and writes their store through the app,
// shows what it tells of them, and leaves it the runs, their schedules and triggers, the tools of
// the replies and the chats agents start.
const workflow = '44444444-4444-4444-8444-444444444444';
const at = '2026-12-20T09:00:00.000Z';
const definition = {
  name: 'Nightly review',
  description: '',
  graph: {
    nodes: [
      { id: 'start', key: 'start', type: 'start', title: 'Start', config: { trigger: 'manual' } },
      {
        id: 'review',
        key: 'review',
        type: 'agent',
        title: 'Review',
        config: { prompt: 'Review.' },
      },
      { id: 'end', key: 'end', type: 'end', title: 'End', config: { output: '{{review.output}}' } },
    ],
    edges: [
      { id: 'a', source: 'start', target: 'review' },
      { id: 'b', source: 'review', target: 'end' },
    ],
  },
  runsOn: installation.id,
  elsewhere: true,
  createdAt: at,
  updatedAt: at,
  createdBy: { kind: 'user' },
  updatedBy: { kind: 'user' },
};
const workflowMode = (page: Page) => page.getByRole('tab', { name: /^Workflow/ });
/** What the window asked of the workflow store, in order. */
const asked = async (page: Page) =>
  ((await called(page, 'workflow_store')) as any[]).map((args) => args.request);

test('the window shows the workflows its app runs and leaves running them to it', async ({
  page,
}) => {
  const flows = memoryWorkflows();
  await flows.put({ id: workflow, kind: 'definition', expected: null, body: definition });
  await desktop(page, () => {}, { workflows: flows });
  await page.goto('/');
  await expect(page.getByLabel('Message', { exact: true })).toBeVisible(loading);
  await workflowMode(page).click();
  await expect(workflowMode(page)).toHaveAttribute('aria-selected', 'true');
  const item = page
    .getByRole('list', { name: 'Workflows' })
    .locator('.workflow-item')
    .filter({ hasText: 'Nightly review' });
  // The store the app chose lists it, through the app.
  await expect(item).toBeVisible(loading);
  expect(await called(page, 'app_runs_workflows')).toHaveLength(1);
  expect((await asked(page)).some((request) => request.op === 'list')).toBe(true);
  // Tool calls of the replies this computer runs are the app's to answer, a chat's included.
  for (const tool of ['workflow_list', 'chat_start'])
    await page.evaluate(
      (tool) =>
        (window as any).app.calls({
          id: crypto.randomUUID(),
          runId: crypto.randomUUID(),
          conversationId: crypto.randomUUID(),
          connectionId: null,
          tool,
          input: tool === 'chat_start' ? { text: 'Review this.' } : {},
          mission: null,
        }),
      tool,
    );
  // Run starts at once, its run written through the app, which drives it.
  await item.click();
  const graph = page.locator('.workflow-main');
  await graph.getByRole('button', { name: 'Run', exact: true }).click();
  await expect(graph.locator('.run-status')).toHaveText('Running', loading);
  const put = (await asked(page)).find((request) => request.op === 'put');
  expect(put).toMatchObject({ kind: 'run', expected: null });
  expect(put.body).toMatchObject({ status: 'running', definition: { id: workflow } });
  // The app's run ends; it tells the window, which reads the store again and shows the end.
  const read = await flows.read([put.id]);
  const done = { ...read.docs[0].body, status: 'completed', endedAt: at, output: 'Reviewed.' };
  await flows.put({ id: put.id, kind: 'run', expected: read.docs[0].revision, body: done });
  const { revision } = await flows.list(0);
  await page.evaluate(
    ({ revision, run }) => (window as any).app.workflows({ revision, driving: [run], running: 0 }),
    { revision, run: put.id },
  );
  await expect(graph.locator('.run-status')).toHaveText('Completed', loading);
  // Nothing of it ran in the window: no store files, leases, tool answers or calls taken over.
  for (const command of [
    'answer_workflow_call',
    'pending_workflow_calls',
    'workflow_file_read',
    'workflow_file_write',
    'workflow_file_names',
    'run_agent',
    'send_message',
  ])
    expect(await called(page, command), command).toEqual([]);
  expect((await asked(page)).filter((request) => request.op === 'put')).toHaveLength(1);
  // What the app says went wrong shows as the store's error does.
  await page.evaluate(() =>
    (window as any).app.workflows({ error: 'The workflow store answered 503.' }),
  );
  await expect(page.getByText('The workflow store answered 503.')).toBeVisible(loading);
});
