import assert from 'node:assert/strict';
import { join } from 'node:path';
import fs from 'node:fs';
import { randomUUID } from 'node:crypto';
import { largeWorkspace, installation } from '../../../tests/large-workspace.ts';
import { fresh } from './isolation.mjs';

// Exactly the same payload goes to both programs during a comparison.
// Only the filesystem roots and login mode differ from the 1.x performance
// test. Pin the target chats so opening one is one input at either size.
export function workload({ long = false } = {}) {
  const folder = fresh('projects-');
  for (const name of ['studio', 'tools', 'archive']) fs.mkdirSync(join(folder, name));
  const reference = largeWorkspace();
  const workspace = JSON.parse(
    JSON.stringify(reference).replaceAll(
      JSON.stringify('C:\\Projects').slice(1, -1),
      JSON.stringify(folder).slice(1, -1),
    ),
  );
  const [target, second] = workspace.conversations;
  for (const connection of workspace.fleet.connections) {
    connection.profile = 'isolated';
    connection.sharedContext = 'none';
  }
  workspace.pins = [target, second].map((c, i) => ({
    conversationId: c.id,
    at: new Date(Date.UTC(2026, 9, 10 - i)).toISOString(),
  }));
  if (long) {
    // 997 turns, keeping all the expensive diffs and activity in the
    // original turns. The other messages exercise both code and prose.
    const count = target.messages.length;
    for (let i = count / 2; i < 997; i++) {
      for (const n of [0, 1]) {
        const row = structuredClone(target.messages[((2 * i) % count) + n]);
        row.id = randomUUID();
        row.blocks = [{ type: 'markdown', text: 'Entry ' + i + '\n\n' + row.blocks.at(-1).text }];
        delete row.fileChanges;
        delete row.runId;
        target.messages.push(row);
      }
    }
    assert.equal(target.messages.length, 1994);
  }
  const payload = JSON.stringify(workspace);
  fs.writeFileSync(join(folder, 'workspace.json'), payload, { flag: 'wx' });
  return {
    workspace,
    payload,
    folder,
    size: Buffer.byteLength(payload),
    target,
    second,
    installation,
  };
}

export function stageData(data, work) {
  fs.mkdirSync(data, { recursive: true });
  assert.equal(fs.realpathSync.native(data), data);
  for (const [name, text] of Object.entries({
    'installation.json': JSON.stringify(work.installation),
    'workspace.json': work.payload,
    'tray.json': '{"closeToTray":false}',
  }))
    fs.writeFileSync(join(data, name), text, { flag: 'wx' });
}
