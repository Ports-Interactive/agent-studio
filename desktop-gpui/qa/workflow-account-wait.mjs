// The same pool drives ordinary chat selection and Agent steps. The user
// excludes the available account. Only the isolated CLI fixture changes
// availability. Neither device opens an authentication session.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { randomUUID } from 'node:crypto';
import { chromium, webkit } from 'playwright';
import { list } from './accounts.mjs';
import { balanceAccounts } from '../src/workspace/balancing/qa/journey.mjs';
import { travelChecklist, workflowViewer } from './workflow-journey.mjs';

function reviewer() {
  const body = travelChecklist();
  body.name = 'Reviewer';
  body.automatic = false;
  const [start, agent, , done] = body.graph.nodes;
  // No connection ID in the definition. The previous default is still
  // installed and ready, but its exclusion must apply to the worker too.
  agent.type = 'agent';
  agent.title = 'Review';
  agent.config = { provider: 'codex', prompt: 'Review {{input.city}}.' };
  done.position = { x: 144, y: 320 };
  done.config.output = '{{route.output}}';
  body.graph = {
    nodes: [start, agent, done],
    edges: [body.graph.edges[0], { ...body.graph.edges[1], target: done.id }],
  };
  return body;
}

async function exclude({ press, until, input, shot, saved }, first, second) {
  await press('settings');
  await until(
    (s) => s.page === 'Settings' && s.controls['balance-accounts'],
    'Find account balancing',
  );
  async function toggle(id) {
    const end = Date.now() + 15000;
    for (;;) {
      const s = await until((s) => s.controls[id], 'Locate ' + id);
      const [, y, , h] = s.controls[id];
      if (y > 80 && y + h < s.height - 30) return press(id);
      assert(Date.now() < end, 'Could not scroll to ' + id);
      const dy = y + h / 2 - s.height * 0.42;
      input(
        'wheel',
        s.width * 0.61,
        s.height / 2 + 24,
        -120 * Math.sign(dy) * Math.max(1, Math.round(Math.abs(dy) / 63)),
      );
      await pause(340);
    }
  }
  await toggle('balance-accounts');
  await until(
    (s) =>
      s.balance.enabled && s.balance.selected === second && s.balance.settled && !s.balance.busy,
    'Prefer the second account by usage',
  );
  await toggle('balance-' + first);
  await until(
    (s) =>
      !s.saving &&
      !s.balance.busy &&
      s.balance.excluded?.length === 1 &&
      s.balance.excluded[0] === first,
    'Remember the excluded account',
  );
  assert.deepEqual(saved().meta.preferences.balanceExcludedConnections, [first]);
  await shot('workflow-excluded');
  await press('settings');
  await until((s) => s.page === 'Chats', 'Return to the chat');
}

async function waitFor(device, wait) {
  const end = Date.now() + 60000;
  do {
    const { docs } = await device.call('v1/workflows/list', { since: 0 });
    const runs = docs.filter((d) => d.kind === 'run');
    assert(runs.length <= 1);
    if (runs.length) {
      const id = runs[0].id;
      const { docs } = await device.call('v1/workflows/read', { ids: [id], events: { [id]: 0 } });
      const run = docs[0]?.body;
      if (run) {
        assert.notEqual(run.status, 'failed');
        if (wait(run)) return { id, run };
      }
    }
    await pause(150);
  } while (Date.now() < end);
  throw Error('Missing run transition');
}

async function peek({ until, press, shot, page }) {
  await press('open-nav');
  await press('nav-workflow');
  await until((s) => s.drawer && s.controls['flow-item-0'], 'Choose Reviewer');
  await press('flow-item-0');
  const selected = await until(
    (s) => !s.drawer && (s.workflows.status === 'running' || s.controls['flow-runs']),
    'Read pending worker',
  );
  if (!selected.workflows.status) {
    await press('flow-runs');
    await until((s) => s.controls['flow-runs'], 'Open the saved run list');
    await page.keyboard.press('Home');
    await page.keyboard.press('Enter');
  }
  await until(
    (s) =>
      s.workflows.status === 'running' &&
      s.workflows.activations === 2 &&
      !s.workflows.error &&
      !s.running,
    'A phone can read the blocked worker without starting another',
  );
  await shot('workflow-account-required');
}

export async function accountWait({
  relay,
  out,
  until,
  press,
  saved,
  shot,
  input,
  profile,
  device,
}) {
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  assert(existsSync(join(profile, '.studio-qa')));
  assert(existsSync(join(profile, '.balance-qa.json')));
  const { first, second } = balanceAccounts(
    JSON.parse(readFileSync(join(profile, 'workspace.json'), 'utf8')),
  );
  for (const id of [first, second]) assert.match(id, /^[0-9a-f-]{36}$/i);
  assert.equal(saved().chats.length, 0);
  let frame;
  const wait = async (test, ...rest) => {
    await until(
      (s) => {
        frame = s;
        return test(s);
      },
      ...rest,
    );
    return frame;
  };
  const ui = { press, shot, saved, input, until: wait, state: () => frame };
  await exclude(ui, first, second);
  const marker = join(profile, '.workflow-login-required');
  const availability = async (login) => {
    // The disabled marker is another random non-account UUID. Never
    // modify, rename or delete the synthetic profile or its CLI data.
    writeFileSync(marker, login ? second : randomUUID(), { flag: login ? 'wx' : 'w' });
    await press('connections');
    await wait(
      (s) => s.page === 'Connections' && s.available === (login ? 3 : 4) && !s.inventory.checking,
      login ? 'One isolated login is unavailable' : 'The same login is ready',
    );
    await list(ui)('exit-connections');
    await wait((s) => s.page === 'Chats', 'Close Connections');
  };
  await availability(true);
  const definition = randomUUID();
  await device.call(
    'v1/workflows/' + definition,
    { kind: 'definition', expected: null, events: [], body: reviewer() },
    'PUT',
  );
  await press('nav-workflow');
  await until((s) => s.controls['flow-item-0'], 'Find Reviewer');
  await press('flow-item-0');
  await until(
    (s) =>
      s.workflows.editing &&
      s.workflows.steps === 3 &&
      !s.workflows.issues &&
      s.controls['flow-run'],
    'Open the test definition',
  );
  await press('flow-run');
  await press('flow-confirm');
  await until(
    (s) => s.workflows.status === 'running' && s.workflows.activations === 2 && !s.running,
    'Wait without sending a message',
  );
  const { id, run } = await waitFor(
    device,
    (run) => run.activations[1]?.waitFor === 'ready' || run.status === 'completed',
  );
  assert.equal(run.status, 'running');
  assert.equal(run.agents.length, 0);
  assert.match(run.detail, /Codex secondary needs sign-in/);
  assert.equal(saved().chats.length, 0);
  await shot('workflow-account-required');
  for (const engine of [chromium, webkit]) {
    if (
      process.argv.includes('--native-only') ||
      (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name())
    )
      continue;
    await workflowViewer(engine, relay, out, peek);
  }
  assert.equal(saved().chats.length, 0, 'No worker may run under the excluded connection');
  await availability(false);
  const accepted = await waitFor(device, (run) => run.status === 'completed');
  assert.equal(accepted.id, id);
  assert.equal(accepted.run.agents.length, 1);
  assert.equal(accepted.run.agents[0].connectionId, second);
  assert.equal(accepted.run.output, 'Codex answer');
  await until(
    (s) => s.workflows.status === 'completed' && !s.saving && !s.running && !s.workflows.error,
    'Finish on the restored account',
  );
  const { meta, chats } = saved();
  assert.deepEqual(meta.preferences.balanceExcludedConnections, [first]);
  assert.equal(chats.length, 1);
  assert.equal(chats[0].messages.length, 2);
  assert.equal(chats[0].settings.connectionId, second);
  assert.equal(chats[0].messages[0].sentBy, 'workflow');
  assert.equal(chats[0].messages[1].status, 'complete');
  await shot('workflow-account-resumed');
  console.log('Exclusive account wait, sign-in recovery and one committed worker passed');
}
