// A paused network hop and the loopback server's synthetic clock exercise
// renewal and expiration with the paired desktop and actual GPUI controls.
import assert from 'node:assert/strict';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';
import { leaseProbe } from '../../../relay-client/tests/leases.mjs';

export async function leases(driver, claude, choose, open) {
  const { relay, desktop, name, press, shot, until } = driver;
  const host = claude.environmentId;
  const session = desktop.saved().meta.appSessions?.findLast((s) => s.environmentId === host);
  assert(session?.id, 'Active desktop session');
  const probe = leaseProbe(relay, testDevice(relay), host, session.id);
  const ids = relay.observeSignIns();
  const reported = async (id) => {
    await until(
      (s) => !s.login.pending && s.login.phase === 'failed' && s.controls['retry-login'],
      'Expose the expired remote sign-in',
    );
    await probe.released(id);
    await until((s) => s.available === 4 && s.relay === 'Connected', 'Restore host presence');
  };
  const retry = async () => {
    const previous = ids.length;
    await press('retry-login');
    await until(
      (s) => s.login.phase === 'waiting' && s.login.pending === 1 && s.controls['cancel-login'],
      'Retry creates a fresh login on the selected host',
    );
    assert.equal(ids.length, previous + 1);
    return ids.at(-1);
  };
  const stopped = async (id) => {
    await until((s) => !s.panel && !s.login.pending, 'Receive cancellation from this computer');
    await probe.released(id);
    assert.equal(relay.counts.get('POST /v1/jobs/' + id + '/cancel'), 1);
  };

  const lost = await probe.lostClaim(async () => {
    const submitted = driver.page.waitForResponse((response) => {
      const request = response.request();
      return (
        request.method() === 'POST' &&
        response.url() === relay.origin + '/v1/jobs' &&
        request.postDataJSON()?.method === 'signIn'
      );
    });
    await choose('sign-in-' + claude.id);
    await until((s) => s.login.pending === 1 && ids.length === 1, 'Submit one login');
    assert((await submitted).ok());
    return ids[0];
  });
  await reported(lost);
  await shot('expired-claim');
  assert.equal(ids.length, 1);
  assert.equal(relay.counts.has('PUT /v1/jobs/' + lost), false);
  const renewed = await retry();
  await probe.renew(renewed, async () => {
    await until(
      (s) => s.login.pending === 1 && s.login.phase === 'waiting' && s.available === 4,
      'Keep the same provider login over the transfer stall',
    );
    relay.offline = true;
    try {
      await Promise.all([
        desktop.until((s) => s.relay === 'Reconnecting', 'Detect the interrupted relay on Windows'),
        until(
          (s) => s.relay === 'Reconnecting' && s.login.pending === 1 && s.login.phase === 'waiting',
          'Keep the pending login during reconnection',
        ),
      ]);
      relay.advance(20000);
    } finally {
      relay.offline = false;
    }
    await Promise.all([
      desktop.until((s) => s.relay === 'Connected', 'Rejoin the same workspace'),
      until(
        (s) =>
          s.relay === 'Connected' &&
          s.login.pending === 1 &&
          s.login.phase === 'waiting' &&
          s.available === 4,
        'Rejoin the same remote sign-in',
      ),
    ]);
    const resumed = await probe.read(renewed);
    assert(resumed.status === 'running' && !resumed.cancel && resumed.target === host);
    assert.equal(ids.length, 2, 'Do not replay an outstanding sign-in after reconnection');
    await press('cancel-login');
    await until(
      (s) =>
        s.login.cancelling &&
        s.login.pending === 1 &&
        relay.counts.get('POST /v1/jobs/' + renewed + '/cancel') === 1,
      'Wait for the host confirmation',
    );
    await shot('cancelling-login');
  });
  await stopped(renewed);

  await open();
  assert.equal(ids.length, 3);
  const expired = ids.at(-1);
  const transfer = await probe.pauseUpdate(expired);
  try {
    relay.advance(46000);
    await until((s) => !s.login.pending && s.login.phase === 'failed', 'Detect a stopped host');
  } finally {
    transfer.release();
  }
  await reported(expired);
  const fresh = await retry();
  await press('cancel-login');
  await stopped(fresh);
  assert.equal(new Set(ids).size, 4);
  assert.equal(ids.length, 4);
  assert.equal(relay.counts.has('POST /v1/jobs/' + lost + '/cancel'), false);
  assert.equal(relay.counts.has('POST /v1/jobs/' + expired + '/cancel'), false);
  console.log(
    name,
    'passed host session, lost claim, stalled lease, reconnection and fresh sign-in after expiry',
  );
}
