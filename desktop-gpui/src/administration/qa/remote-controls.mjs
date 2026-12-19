// Drives a paired GPUI phone against the isolated desktop and bundled CLI fixtures.
// Sign-in never opens a browser, submits an account key or contacts an external service.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';
import { list as accountControl } from '../../../qa/accounts.mjs';
import { distribution } from './distribution.mjs';

export async function remoteControls(driver) {
  const { relay, name, desktop, press, shot, page, until } = driver;
  const { fleet } = desktop.saved().meta;
  const claude = fleet.connections.find((c) =>
    fleet.accounts.some((a) => a.id === c.accountId && a.provider === 'claude'),
  );
  assert(claude, 'Isolated Claude account');
  await press('open-nav');
  await press('connections');
  await until((s) => s.page === 'Connections' && s.accounts.count === 4, 'Show Connections');
  const choose = accountControl(driver);
  const open = async () => {
    await choose('sign-in-' + claude.id);
    await until(
      (s) =>
        s.login.phase === 'waiting' &&
        s.login.code &&
        s.login.pending === 1 &&
        s.controls['cancel-login'],
      'Remote sign-in ready',
    );
    assert.equal(page.context().pages().length, 1);
  };
  if (process.argv.includes('--leases')) {
    const { leases } = await import('./leases.mjs');
    return leases(driver, claude, choose, open);
  }
  const cancellations = () =>
    [...relay.counts.keys()].filter((key) => /^POST \/v1\/jobs\/[0-9a-f-]+\/cancel$/.test(key));
  const before = new Set(cancellations());
  await open();
  relay.fault = 'reject-cancel';
  await press('cancel-login');
  await until(
    (s) =>
      s.login.error &&
      s.login.phase === 'waiting' &&
      s.login.pending === 1 &&
      s.controls['cancel-login'],
    'Keep the remote ticket after a refused cancellation',
  );
  await shot('retry-cancel-login');
  const failed = cancellations().filter((key) => !before.has(key));
  assert.equal(failed.length, 1);
  assert.equal(relay.counts.get(failed[0]), 1);
  // The retry is accepted but its response is interrupted. Reconcile by id.
  relay.fault = 'lose-cancel';
  await press('cancel-login');
  await until(
    (s) => !s.panel && !s.login.pending,
    'Confirm cancellation after losing the response',
  );
  assert.equal(relay.counts.get(failed[0]), 2, 'Do not replay the request');
  await open();
  await press('login-code');
  await page.keyboard.insertText('test#test-state');
  await press('signin-code');
  await until((s) => !s.panel && !s.login.pending && s.available === 4, 'Fresh synthetic sign-in');
  assert.equal(relay.counts.get(failed[0]), 2);
  assert(!JSON.stringify(desktop.saved()).includes('test#test-state'));
  await choose('exit-connections');
  await until((s) => s.page === 'Chats', 'Back to chats');
  await distribution(driver);
  await press('open-nav');
  await press('connections');
  await until((s) => s.page === 'Connections' && s.accounts.count === 4, 'Return to Connections');
  const previous = new Set(cancellations());
  await open();
  await press('close-panel');
  await until((s) => !s.panel && s.login.pending === 1, 'Keep signing in in the background');
  await choose('relay-configure');
  await press('sign-out');
  const gate = await until(
    (s) => !s.ready && s.relay === 'Disconnected' && s.controls.pair,
    'Sign out with an unsettled login',
  );
  assert(!gate.panel && !gate.login.pending && !gate.chats && !gate.draft);
  const scope = cancellations().filter((key) => !previous.has(key));
  assert.equal(scope.length, 1, 'Stop the one pending login before retiring the workspace');
  const path = scope[0].slice('POST /'.length, -'/cancel'.length);
  const observer = testDevice(relay);
  const deadline = Date.now() + 18000;
  for (;;) {
    const job = await observer.call(path);
    assert(job.cancel && job.method === 'signIn' && job.args.connectionId === claude.id);
    if (job.status === 'complete') {
      assert(job.result.phase === 'cancelled' && !job.result.url);
      break;
    }
    assert(job.status === 'running' && Date.now() < deadline, 'Host received the cancellation');
    await pause(150);
  }
  assert.equal(relay.counts.get(scope[0]), 1);
  assert.equal(relay.counts.get(failed[0]), 2);
  console.log(
    name,
    'passed refused cancellation, lost response, fresh sign-in and explicit logout',
  );
}
