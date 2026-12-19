import assert from 'node:assert/strict';
import { oldViewer } from '../../../relay-client/tests/handoff.mjs';
export const transferPrompt = (name) => 'Transfer fixture ' + name;
export async function beforeTransfer({ press, send, until }) {
  for (const name of ['chromium', 'webkit']) {
    if (name === 'webkit') {
      await press('nav-add');
      await until((s) => !s.messages, 'New transfer conversation');
    }
    await send(transferPrompt(name));
    await until(
      (s) => s.messages === 2 && !s.saving && s.outcome === 'complete',
      'Save the transfer test conversation',
    );
  }
}

export async function transfer({ relay, name, page, desktop, press, shot, until }) {
  const { saved } = desktop;
  const find = () =>
    saved().chats.find((c) => c.messages[0].blocks.some((b) => b.text === transferPrompt(name)));
  const chat = find();
  assert(chat && chat.messages.length === 2);
  await until((s) => s.ready && s.chats === 2 && !s.saving, 'Receive both conversations');
  const old = await oldViewer(page, relay, chat.id, 'From 1.x ' + name);
  const runs = relay.observeRuns();
  const current = async () => {
    assert.equal((await old.read()).title, old.base.title);
    assert.equal(find().title, old.base.title);
    assert.deepEqual(runs, []);
  };
  await old.seed();
  await page.reload();
  await until(
    (s) => s.ready && s.chats === 2 && !s.saving && s.available === 4,
    'Restore current workspace before review',
    45000,
  );
  await current();
  await old.unchanged();
  await press('open-nav');
  await press('connections');
  const panel = async () => {
    await press('relay-configure');
    await until((s) => s.panel && s.controls['transfer-review'], 'Offer an explicit transfer');
  };
  const review = async (ready = 3) => {
    await press('transfer-review');
    const frame = await until(
      (s) => s.sync.handoff.review && !s.sync.handoff.busy,
      'Read old changes after explicit review',
    );
    assert.equal(frame.sync.handoff.ready, ready);
    assert.equal(frame.sync.handoff.skipped, 4 - ready);
    assert(frame.controls['transfer-apply'] && frame.controls['transfer-cancel']);
  };
  await panel();
  await review();
  await shot('transfer-review');
  await press('transfer-cancel');
  await until(
    (s) => s.controls['transfer-review'] && !s.sync.handoff.review,
    'Close the review without importing',
  );
  await current();
  await review();
  const delayed = relay.pauseMetadata(true, 'revision');
  try {
    await press('transfer-apply');
    await until(
      (s) => s.sync.handoff.busy && delayed.pending,
      'Pause confirmation during the revision check',
    );
    await press('close-panel');
    await until((s) => !s.panel && !s.sync.handoff.busy, 'Closing cancels the pending request');
  } finally {
    delayed.release();
  }
  await panel();
  await review();
  await current();
  await old.change();
  await press('transfer-apply');
  await until(
    (s) => s.sync.handoff.error && !s.sync.handoff.busy && !s.sync.handoff.review,
    'Refuse a stale review',
  );
  await current();
  await old.seed();
  await review();
  await old.quota();
  await press('transfer-apply');
  await until(
    (s) => s.sync.handoff.error && !s.sync.handoff.busy && !s.sync.handoff.review,
    'Roll back on a failed cache write',
  );
  await current();
  await old.unchanged();
  await shot('transfer-write-failed');
  const peers = process.argv.includes('--cross-tab');
  if (peers) {
    const { changedTabs } = await import('./handoff-tabs.mjs');
    await changedTabs({ relay, name, page, press, until, review, current, old, chat, shot });
  } else await review();
  await press('transfer-apply');
  await until(
    (s) => s.sync.handoff.imported && !s.saving && !s.sync.handoff.error,
    'Apply the exact reviewed snapshot',
  );
  await desktop.until(
    (s) =>
      !s.saving &&
      !s.running &&
      find()?.title === old.label &&
      saved().meta.codexInstructions === 'Updated ' + old.label,
    'Transfer the accepted title and instructions to Windows',
    30000,
  );
  assert.equal(find().messages.length, chat.messages.length);
  assert(!saved().meta.queuedMessages?.length);
  assert.equal((await old.read()).title, old.label);
  await old.unchanged();
  await shot('transfer-complete');
  await press('close-panel');
  await press('exit-connections');
  await page.reload();
  await until(
    (s) => s.ready && s.chats === 2 && s.available === 4,
    'Restore the imported workspace',
    45000,
  );
  await press('open-nav');
  await press('open-' + chat.id);
  await until(
    (s) =>
      s.messages === 2 &&
      s.draft === (peers ? 0 : old.draft.length) &&
      !s.running &&
      !s.queue &&
      !s.saving,
    peers ? 'Do not revive the discarded draft' : 'Restore only the unpublished draft',
  );
  await old.unchanged();
  assert.deepEqual(runs, []);
  await shot('transfer-draft');
  console.log(
    name,
    'passed reviewed 1.x change transfer, cancellation, stale source, atomic rollback and draft recovery',
  );
}
