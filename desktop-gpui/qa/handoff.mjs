// Exercise Claude stream-json in the Windows host with a test CLI. The
// background task starts and ends in the same child. Reload each paired
// viewer after completion and check both replies survive.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { preferences } from './preferences.mjs';

export async function handoff(driver) {
  const { name, saved, shot, send, state, until, profile, page } = driver;
  const { newChat, select } = preferences(driver);
  if ((await state()).messages) await newChat();
  const account = await select('claude');
  const first = '[background-handoff] ' + name;
  const second = 'Read the pending report for ' + name;
  const chat = () => saved().chats.find((c) => c.messages[0]?.blocks?.[0]?.text === first);
  const records = () =>
    readFileSync(join(profile, 'profiles', 'claude', account, 'fixture.jsonl'), 'utf8')
      .trim()
      .split('\n')
      .map((line) => JSON.parse(line));
  const disk = async (test, context) => {
    const deadline = Date.now() + 30000;
    for (;;) {
      try {
        const c = chat();
        if (c && test(c)) return c;
      } catch (e) {
        if (e.code !== 'ENOENT') throw e;
      }
      assert(Date.now() < deadline, context);
      await pause(100);
    }
  };
  await send(first);
  await until(
    (s) => s.messages === 2 && s.outcome === 'running' && s.composition.handoff && !s.saving,
    'Start a background workflow',
  );
  const before = await disk(
    (c) => c.messages[1].backgroundWait > 0,
    'Host entered an idle stretch',
  );
  assert.equal(before.messages[1].status, 'running');
  const started = records()
    .filter((event) => event.method === 'workflow-start')
    .at(-1);
  assert.ok(started);
  await shot('handoff-waiting');
  await send(second);
  await until(
    (s) => s.messages === 4 && !s.queue && !s.saving && s.outcome === 'complete' && !s.running,
    'Accepted handoff finished in this chat',
    45000,
  );
  const after = await disk(
    (c) =>
      c.messages.length === 4 &&
      c.messages[1].status === 'complete' &&
      c.messages[3].status === 'complete',
    'Both replies reached disk',
  );
  const [user, old, next, reply] = after.messages;
  assert.equal(user.id, before.messages[0].id);
  assert.equal(old.id, before.messages[1].id);
  assert.equal(old.backgroundWait, undefined);
  assert.equal(next.blocks[0].text, second);
  assert.equal(reply.tookOver, old.id);
  assert.ok(old.modelName);
  assert.equal(reply.modelName, old.modelName);
  assert.notEqual(reply.runId, old.runId);
  assert(old.blocks.some((b) => b.text === 'Waiting for the background report.'));
  assert(reply.blocks.some((b) => b.text === 'Received the pending report.'));
  assert.deepEqual(
    (saved().meta.queuedMessages ?? []).filter((q) => q.conversationId === after.id),
    [],
  );
  const finished = records().filter(
    (event) => event.method === 'workflow-complete' && event.task === started.task,
  );
  assert.equal(finished.length, 1);
  assert.equal(finished[0].process, started.process);
  await shot('handoff-complete');
  if (page) {
    await page.reload();
    await until((s) => s.ready && s.available === 4, 'Recover viewer session after handoff');
    if ((await state()).messages !== 4) {
      await driver.press('open-nav');
      await driver.press('open-' + after.id);
    }
    await until(
      (s) => s.messages === 4 && s.outcome === 'complete' && !s.queue && !s.running,
      'Reopen handoff after viewer restart',
    );
  }
  console.log(name, 'passed Claude background handoff with two recorded replies and one process');
}
