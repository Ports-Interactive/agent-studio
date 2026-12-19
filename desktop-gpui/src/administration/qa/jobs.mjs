import assert from 'node:assert/strict';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';

export async function remoteJobs({ relay, name, desktop, type, press, shot, until }) {
  const { call } = testDevice(relay);
  const runs = relay.observeRuns();
  const terminal = (status) => (s) => !s.running && !s.saving && s.outcome === status;
  const local = (id) => desktop.saved().chats.find((c) => c.messages.some((m) => m.runId === id));
  const active = (id) => local(id)?.messages.find((m) => m.runId === id);
  const read = (id) => call('v1/jobs/' + id);
  const count = (id) => relay.counts.get('POST /v1/jobs/' + id + '/cancel') ?? 0;
  const send = async (text) => {
    await type(text);
    await press('submit');
  };

  // The first request never reached the relay. An absent job must finish as
  // an error without an automatic resubmission on the next successful poll.
  relay.fault = 'reject-run';
  await send('Remote job from ' + name);
  await until(
    (s) => s.messages === 2 && terminal('error')(s),
    'Show rejected remote submit',
    30000,
  );
  const [failed] = runs;
  assert(failed);
  await assert.rejects(read(failed), /404/);
  await desktop.until(
    (s) => !s.saving && active(failed)?.status === 'error',
    'Persist rejected run',
  );
  await shot('remote-unavailable');
  assert.deepEqual(runs, [failed]);

  // This retry is explicit. This time the response is lost after the server
  // accepted the request. Read the live status by id and process one answer.
  relay.fault = 'lose-run';
  await press('retry-reply');
  await until(
    (s) => s.messages === 2 && terminal('complete')(s),
    'Recover the existing job by id',
    30000,
  );
  const [, completed] = runs;
  assert(completed && completed !== failed);
  await desktop.until(
    (s) => !s.saving && active(completed)?.status === 'complete',
    'Persist one successful answer',
  );
  assert.equal(local(completed).messages.length, 2);
  assert.equal((await read(completed)).status, 'complete');
  assert.deepEqual(runs, [failed, completed]);

  // Keep the same synthetic provider process active through a failed Stop.
  await send('[hold] Stop test ' + name);
  await until((s) => s.running === 1 && !s.saving && runs.length > 2, 'Submit the held job');
  const held = runs[2];
  await desktop.until(
    (s) => s.running === 1 && !s.saving && active(held)?.status === 'running',
    'Desktop owns the held run',
  );
  assert.equal((await read(held)).cancel, false);
  relay.fault = 'reject-cancel';
  await press('submit');
  await until(
    (s) => s.running === 1 && s.warning && count(held) === 1,
    'Release Stop after a rejected cancellation',
  );
  const waiting = await read(held);
  assert.equal(waiting.status, 'running');
  assert.equal(waiting.cancel, false);
  await shot('remote-cancel-rejected');

  // The second Stop is accepted, but its response goes missing. The next
  // status read must notice the cancellation without another POST.
  relay.fault = 'lose-cancel';
  await press('submit');
  await until(terminal('cancelled'), 'Recognize the accepted cancellation', 30000);
  await desktop.until(
    (s) => !s.running && !s.saving && active(held)?.status === 'cancelled',
    'Cancel the exact remote run',
    30000,
  );
  assert.equal((await read(held)).status, 'cancelled');
  assert.equal(count(held), 2);
  assert.equal(count(completed), 0);
  assert.equal(active(completed).status, 'complete');
  assert.deepEqual(runs, [failed, completed, held]);
  await shot('remote-cancelled');
  console.log(
    name,
    'passed failed submit, lost acknowledgment and explicit remote cancellation retry',
  );
}
