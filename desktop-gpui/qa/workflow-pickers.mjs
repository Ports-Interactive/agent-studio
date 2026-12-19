// Workflows inspect the real Saved Screens shelf, including response lifetime
// across private workspace switches. Everything uses disposable fixtures.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { testDevice } from '../relay-client/tests/fixture.mjs';
import { workflowViewer, travelChecklist } from './workflow-journey.mjs';

async function seed(device, conn, id = randomUUID()) {
  const body = travelChecklist();
  const [start, second, third, fourth] = body.graph.nodes;
  body.automatic = false;
  body.name = 'Screen list';
  const leaf = (node, type, config) => ({ ...node, type, title: type, config });
  body.graph.nodes = [
    start,
    leaf(second, 'screenData', {
      op: 'load',
      environmentId: conn.environmentId,
      screenId: '',
      key: 'report',
    }),
    leaf(third, 'screenAction', {
      environmentId: conn.environmentId,
      screenId: '',
      action: 'count',
    }),
    leaf(fourth, 'agent', { provider: 'codex', connectionId: conn.id, prompt: 'Read a report.' }),
  ];
  body.graph.edges = body.graph.edges.slice(0, 3);
  body.graph.edges[2].sourcePort = 'out';
  const put = await device.call(
    'v1/workflows/' + id,
    { kind: 'definition', body, expected: null, events: [] },
    'PUT',
  );
  assert(put.ok);
  return { id, device };
}

async function open({ page, until, press }) {
  if (page) await press('open-nav');
  await press('nav-workflow');
  await until((s) => s.controls['flow-item-0'], 'Registered definition');
  await press('flow-item-0');
  await until(
    (s) =>
      s.workflows?.editing && s.workflows.steps === 4 && !s.drawer && s.controls['flow-card-3'],
    'Definition loaded',
  );
}

async function inspector({ press, until, page, shot, name, visible }, { device, id }, expected) {
  const current = async () =>
    (await device.call('v1/workflows/read', { ids: [id], events: {} })).docs[0];
  let revision = (await current()).revision;
  const pick = async (i, field, option) => {
    const key = 'flow-' + field;
    await until((s) => s.controls[key], key);
    if (page) await visible(key);
    await press(key);
    await until((s) => s.controls['flow-option-' + option], 'Show ' + key + ' choice ' + option);
    await shot(field + '-' + i + '-' + option);
    await press('flow-option-' + option);
    await until(
      (s) =>
        !s.controls['flow-option-0'] &&
        s.workflows.revision > revision &&
        !s.workflows.pending &&
        !s.workflows.error,
      'Saved ' + key,
    );
    const doc = await current();
    assert.equal(doc.revision, ++revision);
    return doc.body.graph.nodes[i].config;
  };
  for (const i of [1, 2]) {
    await press('flow-card-' + i);
    await until(
      (s) => s.workflows.screenChoices === 1 && s.controls['flow-screen'],
      'Load screen choices without the Screens drawer',
    );
    const config = await pick(i, 'screen', 0);
    assert.equal(config.screenId, expected);
    await press('flow-close-settings');
    await until(
      (s) => s.workflows.panel === 'closed' && !s.controls['flow-close-settings'],
      'Return to full canvas',
    );
  }
  if (!page) {
    await press('flow-card-3');
    const fixture = await pick(3, 'step-model', 1);
    assert.equal(fixture.model, 'fixture');
    assert.equal(fixture.reasoning, 'high');
    const value = async (i, effort, persistent) => {
      const config = await pick(3, 'step-reasoning', i);
      assert.equal(!!config.persistent, persistent);
      assert.equal(config.reasoning, effort);
    };
    await value(4, 'high', true);
    await value(1, 'low', false);
    await value(4, 'low', true);
    const other = await pick(3, 'step-model', 2);
    assert.equal(other.model, 'fixture-2');
    assert(!other.persistent);
    await press('flow-step-reasoning');
    await until(
      (s) => s.controls['flow-option-0'] && !s.controls['flow-option-4'],
      'Second model has no Persistent level',
    );
    await press('flow-option-0');
    await until((s) => !s.controls['flow-option-0'] && !s.workflows.pending, 'Close reasoning');
    await press('flow-close-settings');
    await until((s) => s.workflows.panel === 'closed', 'Exit agent settings');
  }
  console.log(name, 'screen action and data choices persisted');
}

async function switchWorkspace(ui, relay, desktop, conn, member, fleet) {
  const { page, until, press, login, name } = ui;
  assert(page);
  const separate = testDevice(relay, undefined, member.token);
  await separate.call('v1/state/patch', { revision: 0, meta: { fleet } });
  await seed(separate, conn, desktop.id);
  const selected = (await separate.call('v1/state/meta')).meta.fleet;
  assert.equal(selected.environments[0].id, conn.environmentId);
  const held = relay.pauseScreenList();
  try {
    await press('flow-card-1');
    await until(
      (s) => held.pending && s.workflows.screenChoices === 1,
      'Hold a completed screen lookup from the old workspace',
    );
    await press('flow-close-settings');
    await press('open-nav');
    await press('connections');
    await press('relay-configure');
    await press('sign-out');
    await until(
      (s) => s.controls.pair && !s.ready && !s.workflows?.visible,
      'Old shelf retired before re-pairing',
    );
    await login(member.token);
    await open(ui);
    await press('flow-card-1');
    await until(
      (s) => s.controls['flow-screen'] && s.workflows.screenChoices === 0,
      'Reused ids cannot inherit shelf options',
    );
  } finally {
    held.release();
  }
  await pause(700);
  const state = await page.evaluate(() => window.studioFrame);
  assert.equal(state.workflows.screenChoices, 0);
  assert(!state.screens?.count);
  const doc = (await separate.call('v1/workflows/read', { ids: [desktop.id], events: {} })).docs[0];
  assert.equal(doc.revision, 1);
  assert.equal(doc.body.graph.nodes[1].config.screenId, '');
  console.log(
    name,
    'retired read did not cross private workspaces with matching computer, document and node ids',
  );
}

export async function pickers({ relay, out, until, press, send, saved, shot, device, conn }) {
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  let agent;
  await until((s) => {
    agent = s.provider;
    return s.models > 0 && s.auth === 'ready' && !s.messages;
  }, 'Ready to prepare a screen');
  if (agent !== 'codex') {
    await press('location-2');
    await press('agent-' + conn.id);
  }
  await until((s) => s.models >= 2 && s.provider === 'codex' && !s.panel, 'Read synthetic models');
  await send('[screen]');
  await until(
    (s) => s.outcome === 'complete' && !s.saving && !s.running,
    'Create an isolated saved screen',
  );
  const { meta, chats } = saved();
  const screen = chats[0].messages[1].screens.at(-1).id;
  assert.match(screen, /^[0-9a-f-]{36}$/i);
  const install = async () => seed(device, conn);
  const ui = { until, press, shot, name: 'desktop' };
  const first = await install();
  await open(ui);
  await inspector(ui, first, screen);
  await press('nav-agent');
  if (process.argv.includes('--native-only')) return;
  for (const engine of [chromium, webkit]) {
    if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
    const next = await install();
    const member = await device.call('v1/workspace-admin/workspaces', {
      name: 'Isolated ' + engine.name(),
      role: 'member',
    });
    await workflowViewer(engine, relay, out, async (ui) => {
      await open(ui);
      await inspector(ui, next, screen);
      await switchWorkspace(ui, relay, next, conn, member, meta.fleet);
    });
  }
  assert(
    (await device.call('v1/workflows/list', { since: 0 })).docs.every(
      (d) => d.kind === 'definition',
    ),
  );
}
