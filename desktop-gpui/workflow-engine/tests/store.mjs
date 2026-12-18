import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { memoryFiles, workflowStore } from '../../../src/lib/workflow-store.ts';

const { files, id } = JSON.parse(readFileSync(0, 'utf8'));
const memory = memoryFiles(files);
const store = workflowStore(memory);
await store.ready;
const history = await store.read([id], { [id]: 0 });
assert.equal(history.docs[0].seq, 1002);
assert.equal(history.events[id].length, 1002);
assert.equal(history.events[id].at(-1).text, 'item 0');
const result = await store.put({
  id,
  kind: 'run',
  expected: 2,
  body: { ...history.docs[0].body, status: 'completed' },
  events: [{ kind: 'done', text: 'From the v1 store' }],
});
assert.equal(result.ok, true);
process.stdout.write(JSON.stringify(Object.fromEntries(memory.files)));
