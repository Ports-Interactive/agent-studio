// Real desktop controller and local files. The only test delay is in
// the isolated provider fixture and only for explicitly armed accounts.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { advanceReset } from './limits.mjs';

export async function delayedLimit({
  profile,
  shot,
  send,
  press,
  type,
  start,
  shutdown,
  saved,
  until,
}) {
  assert(existsSync(join(profile, '.studio-qa')));
  const root = join(profile, 'fixture-limit-switch');
  mkdirSync(root);
  await send('Switch while reading [limit]');
  await until(
    (s) =>
      s.outcome === 'error' &&
      !s.running &&
      !s.saving &&
      Object.keys(s.controls).some((key) => key.startsWith('cancel-auto-')),
    'Limit plan',
  );
  const {
    meta: { fleet },
    chats,
  } = saved();
  assert.equal(chats.length, 1);
  const [initial] = chats;
  const { id } = initial;
  const record = () => saved().chats.find((c) => c.id === id);
  const reply = initial.messages[1];
  const cancel = 'cancel-auto-' + reply.id;
  const first = initial.settings.connectionId;
  const other = fleet.connections.filter(
    (c) =>
      c.id !== first && fleet.accounts.some((a) => a.id === c.accountId && a.provider === 'codex'),
  );
  assert.equal(other.length, 1);
  const second = other[0].id;
  const draft = 'Keep this untouched';
  await press('composer-text');
  await type(draft);
  await until((s) => s.draft === draft.length, 'Independent draft');
  const active = join(root, 'active.json');
  async function reopen(phase) {
    await shutdown();
    const due = Date.now() + 7500;
    const reset = Math.floor(due / 1000) + 3600;
    mkdirSync(join(root, phase));
    advanceReset(profile, [id], undefined, due);
    writeFileSync(active, JSON.stringify({ phase, first, second, due, reset }), { flag: 'wx' });
    await start();
    await press('open-' + id);
    await until(
      (s) => s.controls[cancel] && s.draft === draft.length && s.balance.selected === first,
      'Reopen the pending conversation',
    );
    const file = (key) => join(root, phase, key);
    const had = (key) => existsSync(file(key));
    const release = (key) => writeFileSync(file(key + '-release'), '1', { flag: 'wx' });
    await until((s) => s.controls[cancel] && had('first-started'), 'Hold first account reading');
    assert(!had('first-answered') && !had('first-replacement'));
    return { had, release, reset };
  }
  async function choose(key) {
    await press('location-2');
    await press('agent-' + key);
    await until(
      (s) =>
        !s.panel &&
        !s.composition.agentOpen &&
        !s.saving &&
        s.balance.selected === key &&
        record().settings.connectionId === key,
      'Persist next account',
    );
  }
  const change = await reopen('switch');
  await shot('limit-switch-wait');
  await choose(second);
  await until(
    (s) => s.controls[cancel] && change.had('second-started'),
    'Wait on alternate account',
  );
  await choose(first);
  assert.equal(record().messages.length, 2);
  await shot('limit-switch-return');
  change.release('second');
  change.release('first');
  await until(
    (s) =>
      !s.saving &&
      !s.running &&
      s.messages === 2 &&
      s.controls[cancel] &&
      s.draft === draft.length &&
      change.had('first-answered') &&
      change.had('second-answered') &&
      change.had('first-replacement') &&
      Date.parse(record().messages[1].autoContinue.at) > change.reset * 1000,
    'Only the replacement reading advances the deadline',
  );
  const after = record();
  assert.equal(after.settings.connectionId, first);
  assert.equal(after.messages[1].runId, reply.runId);
  assert.equal(Date.parse(after.messages[1].autoContinue.at), change.reset * 1000 + 60_000);
  await shot('limit-switch-ready');
  renameSync(active, join(root, 'switch.json'));

  // Cancel while the next due check is in flight. A successful late reply
  // cannot send, retire the user's decision, or require an extra retry.
  const stop = await reopen('cancel');
  await press(cancel);
  await until(
    (s) => !s.controls[cancel] && !s.saving && record().messages[1].autoContinue.off,
    'Commit cancellation',
  );
  stop.release('first');
  await until(
    (s) =>
      stop.had('first-answered') &&
      !s.saving &&
      !s.running &&
      s.messages === 2 &&
      s.draft === draft.length,
    'Retire late unblocked reading',
  );
  await shot('limit-switch-cancel');
  await shutdown();
  assert(!stop.had('first-replacement'));
  renameSync(active, join(root, 'cancel.json'));
  await start();
  // A cancelled reply no longer keeps its conversation in Active after a restart.
  await press('History');
  await press('open-' + id);
  await until(
    (s) => !s.controls[cancel] && !s.running && s.draft === draft.length && s.messages === 2,
    'Reopen after the cancellation',
  );
  const last = record();
  assert.equal(last.messages[1].autoContinue.off, true);
  assert.equal(last.messages[1].runId, reply.runId);
  assert.equal(last.settings.connectionId, first);
  await shot('limit-switch-restored');
  console.log(
    'Delayed A to B to A, replacement reading, late cancellation, original draft and restart passed',
  );
}
