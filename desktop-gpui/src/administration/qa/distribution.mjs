// The app and relay are real. A disposable second computer answers only the
// selected distribution's metadata. No native WSL command is available to it.
import { randomUUID } from 'node:crypto';
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';

export async function distribution({ relay, desktop, press, name, shot, page, until }) {
  const local = desktop.saved().meta.fleet;
  const original = local.computers[0].id;
  const codex = local.connections.find((c) =>
    local.accounts.some((account) => account.id === c.accountId && account.name === 'Codex QA'),
  );
  assert(codex);
  const owner = testDevice(relay);
  const host = owner.environment;
  const distribution = randomUUID(),
    accountId = randomUUID(),
    computerId = randomUUID(),
    connectionId = randomUUID();
  const virtual = testDevice(relay, distribution);
  const pulse = (connections) =>
    owner.call('v1/heartbeat', { environmentId: host, connections, running: [] });
  const presence = [
    { connectionId, installed: true, auth: 'ready', detail: 'Local fixture', version: '1.2.3' },
  ];
  const modify = async (apply) => {
    const { revision, meta } = await owner.call('v1/state/meta');
    apply(meta, meta.fleet);
    await owner.call('v1/state/patch', { revision, meta });
  };
  const jobs = [];
  let stop = false;
  let failure;
  const run = async () => {
    let beat = 0;
    while (!stop) {
      if (Date.now() >= beat) {
        await pulse(presence);
        beat = Date.now() + 2500;
      }
      for (const { id, method, target, source, args } of await owner.call('v1/jobs')) {
        assert.equal(target, host);
        assert.notEqual(source, host);
        assert.notEqual(source, distribution);
        let result;
        if (method === 'folders') {
          assert.equal(args.environmentId, distribution);
          assert(!args.path || args.path === '/home/test');
          result = {
            path: '/home/test',
            parent: '/home',
            entries: [{ name: 'Projects', path: '/home/test/Projects' }],
            truncated: false,
          };
        } else {
          assert.equal(args.connectionId, connectionId);
          if (method === 'models')
            result = {
              claude: [{ id: 'distribution-fixture', name: 'Distribution', reasoningLevels: [] }],
            };
          else if (method === 'usage') result = { provider: 'claude', limits: [] };
          else if (method === 'context') result = { provider: 'claude', entries: [] };
          else throw Error('Unexpected method for the synthetic distribution');
        }
        jobs.push(method);
        await owner.call('v1/jobs/' + id, { status: 'complete', events: [], result }, 'PUT');
      }
      await pause(100);
    }
  };
  const wait = (predicate, message) =>
    until((s) => {
      if (failure) throw failure;
      return predicate(s);
    }, message);
  const settle = () =>
    page.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))),
    );
  await modify((_, fleet) => {
    fleet.computers.push({ id: computerId, name: 'Routing fixture' });
    fleet.environments.push(
      { id: host, computerId, name: 'Remote Windows', platform: 'windows' },
      {
        id: distribution,
        computerId,
        name: 'Studio QA Linux',
        platform: 'wsl',
        distribution: 'Studio QA Linux',
        discoveredOn: host,
      },
    );
    fleet.accounts.push({ id: accountId, name: 'Routing', provider: 'claude', purpose: 'work' });
    fleet.connections.push({
      id: connectionId,
      accountId,
      environmentId: distribution,
      profile: 'isolated',
      sharedContext: 'none',
    });
  });
  const worker = run().catch((error) => {
    failure = error;
  });
  try {
    await wait(
      (s) => s.composition.scratch && s.available === 5,
      'Discover Windows and its managed distribution',
    );
    await desktop.until(
      (s) => s.accounts.count === 5 && s.available === 5,
      'Show the same remote account in Windows',
    );
    await press('location-0');
    await wait(
      (s) => s.controls['env-' + distribution] && s.controls['env-' + computerId],
      'Show separate computer and WSL choices',
    );
    await shot('managed-distribution');
    await press('env-' + distribution);
    await wait(
      (s) => s.provider === 'claude' && s.models === 2 && jobs.includes('models'),
      'Load models through the machine owning this distribution',
    );
    await press('location-1');
    await wait((s) => s.controls['project-browse'], 'Browse a managed folder');
    await settle();
    await press('project-browse');
    await wait(
      (s) =>
        s.composition.folder?.canUse &&
        s.composition.folder.count === 1 &&
        s.controls['folder-use'] &&
        jobs.includes('folders'),
      'Read the managed Linux folder on its Windows host',
    );
    await shot('distribution-folder');
    await press('folder-use');
    await wait((s) => !s.panel && s.composition.project, 'Use the selected managed folder');
    assert.deepEqual(
      await virtual.call('v1/jobs'),
      [],
      'No work is routed to the virtual environment as a computer',
    );
    await press('location-0');
    await press('env-' + original);
    await wait(
      (s) => !s.composition.project && s.provider === 'claude' && s.models > 0,
      'Return to the original computer',
    );
    await press('location-2');
    await wait(
      (s) => s.controls['agent-' + codex.id] && !s.controls['agent-' + connectionId],
      'Only the accounts on the original computer are selectable',
    );
    await press('agent-' + codex.id);
    await wait((s) => s.provider === 'codex' && s.models > 0, 'Restore the original profile');
  } finally {
    stop = true;
    await worker;
    await pulse([]);
    await modify((meta, fleet) => {
      fleet.computers = fleet.computers.filter((c) => c.id !== computerId);
      fleet.environments = fleet.environments.filter((e) => e.computerId !== computerId);
      fleet.accounts = fleet.accounts.filter((a) => a.id !== accountId);
      fleet.connections = fleet.connections.filter((c) => c.id !== connectionId);
      if (meta.accountColors)
        meta.accountColors = meta.accountColors.filter((a) => a.accountId !== accountId);
    });
  }
  if (failure) throw failure;
  const retired = (s) => s.accounts.count === 4 && s.available === 4 && !s.saving;
  await wait(retired, 'Retire the test distribution');
  await desktop.until(retired, 'Retire cached authentication in Windows');
  console.log(name, 'Windows host selection and managed routing passed using a synthetic WSL peer');
}
