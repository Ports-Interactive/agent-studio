// Isolated signed deliveries through the production relay's v1 protocol implementation.
// Test data and the randomly generated signing secret arrive on an anonymous pipe.
import { readFileSync } from 'node:fs';
import { createHmac } from 'node:crypto';
import assert from 'node:assert/strict';

const { origin, definition, node, secret, signing } = JSON.parse(readFileSync(0, 'utf8'));
const url = new URL(origin);
assert.equal(url.protocol, 'http:');
assert.equal(url.hostname, '127.0.0.1');
url.pathname = '/v1/hooks/' + definition + '/' + node + '/' + secret;

async function deliver(id, title, valid) {
  const body = JSON.stringify({ title });
  const signature = createHmac('sha256', signing).update(body).digest('hex');
  const response = await fetch(url, {
    method: 'POST',
    redirect: 'error',
    body,
    headers: {
      'content-type': 'application/json',
      'x-github-delivery': id,
      'x-hub-signature-256': valid ? 'sha256=' + signature : 'invalid',
      'x-discard-secret': 'fixture',
      'x-github-event': 'push',
    },
  });
  if (!valid) {
    assert.equal(response.status, 401);
    return;
  }
  assert.equal(response.ok, true);
  const result = await response.json();
  assert.equal(typeof result.runId, 'string');
  return result;
}
await deliver('rejected', 'No delivery', false);
const first = await deliver('first', 'First', true);
const again = await deliver('first', 'First', true);
assert.equal(first.runId, again.runId);
assert.equal(again.duplicate, true);
const second = await deliver('second', 'Second', true);
assert.notEqual(first.runId, second.runId);
process.stdout.write(JSON.stringify([first.runId, second.runId]));
