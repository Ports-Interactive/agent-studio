// Only synthetic ids and the 1.x relay's injectable clock are used here.
// Holding one transfer must not prevent the native host's independent heartbeats.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';

export async function eventually(probe, label) {
  const deadline = Date.now() + 20000;
  do {
    const value = await probe();
    if (value) return value;
    await pause(80);
  } while (Date.now() < deadline);
  throw Error(label);
}

export function leaseProbe(relay, observer, target, start) {
  const read = (id) => observer.call('v1/jobs/' + id);
  const pulse = async () => {
    const peers = await observer.call('v1/heartbeat', {
      environmentId: observer.environment,
      connections: [],
      running: [],
    });
    return peers.find((peer) => peer.environmentId === target && peer.online);
  };
  const live = async (id) => {
    const peer = await pulse();
    if (peer?.running.includes(id)) {
      if (start) assert.equal(peer.start, start);
      return peer;
    }
  };
  const released = (id) =>
    eventually(async () => {
      const peer = await pulse();
      return peer && !peer.running.includes(id);
    }, 'Release the old lease after a fresh host heartbeat');
  const pauseUpdate = async (id) => {
    const held = relay.pauseLogin(false, 'update', id);
    try {
      await eventually(() => held.pending, 'Suspend one transfer');
      return held;
    } catch (error) {
      held.release();
      throw error;
    }
  };
  const renew = async (id, check) => {
    const held = await pauseUpdate(id);
    try {
      assert.equal((await read(id)).target, target);
      let peer = await eventually(() => live(id), 'Advertise the pending sign-in');
      const reports = () => relay.counts.get('PUT /v1/jobs/' + id);
      const initial = reports();
      // The server expires unreported jobs after 45 seconds. Only the
      // independent heartbeat can renew a claim during the held transfer.
      for (let i = 0; i < 3; i++) {
        const next = peer.seenAt + 20000;
        relay.advance(20000);
        peer = await eventually(async () => {
          const p = await live(id);
          return p?.seenAt >= next && p;
        }, 'Renew the same lease');
        const job = await read(id);
        assert.equal(job.status, 'running');
        assert.equal(job.cancel, false);
        assert.equal(reports(), initial);
      }
      await check();
    } finally {
      held.release();
    }
  };
  const lostClaim = async (post) => {
    const next = relay.pauseLogin(false, 'claim');
    let id;
    try {
      await eventually(() => next.pending, 'Pause exactly one claim');
      id = await post();
      relay.fault = 'lose-claim';
    } finally {
      next.release();
    }
    await eventually(async () => (await read(id)).status === 'running', 'Claim reached the relay');
    assert.equal(relay.counts.has('PUT /v1/jobs/' + id), false);
    relay.advance(46000);
    return id;
  };
  return { read, released, renew, lostClaim, pauseUpdate };
}
