// A second real GPUI page commits an edit, then a clear, while the first
// page holds a review. Only the newer destination can decide what survives.
import assert from 'node:assert/strict';
import { editor, exchange } from './draft-journey.mjs';
import { eventually } from '../../../relay-client/tests/leases.mjs';

export async function changedTabs({
  relay,
  name,
  page,
  press,
  until,
  review,
  current,
  old,
  chat,
  shot,
}) {
  const received = exchange(relay, chat.id);
  const edit = 'Continue in another tab ' + name;
  const writes = () => relay.counts.get('POST /v1/drafts/write') ?? 0;
  for (const text of [edit, '']) {
    await review(text ? 3 : 2);
    const sibling = await page.context().newPage();
    try {
      await sibling.goto(relay.origin + '/?qa=1');
      const active = await editor(sibling, chat.id, 2);
      await active.until((s) => s.draft === (text ? 0 : edit.length), 'Start from the prior draft');
      relay.offline = true;
      await active.write(text);
      await eventually(() => active.cached(text), 'Commit the second tab while offline');
      await active.until(
        (s) => !s.saving && s.relay === 'Reconnecting',
        'Hold the destination offline',
      );
      await sibling.close();
    } finally {
      if (!sibling.isClosed()) await sibling.close();
      relay.offline = false;
    }
    await until(
      (s) => s.relay === 'Connected' && s.sync.handoff.review && s.controls['transfer-apply'],
      'Recover the first tab with the earlier review',
    );
    assert(!(await received(text)), 'The second tab did not reach the relay');
    const before = writes();
    await press('transfer-apply');
    await until(
      (s) => s.sync.handoff.error && !s.sync.handoff.busy && !s.sync.handoff.review,
      'Reject a stale review after the other tab wrote',
    );
    await eventually(() => received(text), 'Exchange the second tab edit without a reload');
    await current();
    await old.unchanged();
    await shot(text ? 'handoff-tab-edit' : 'handoff-tab-clear');
    assert.equal(writes(), before + 1);
    const prior = relay.counts.get('GET /v1/state/revision');
    await eventually(
      () => relay.counts.get('GET /v1/state/revision') >= prior + 4,
      'Observe ordinary polling after the stale review',
    );
    assert.equal(writes(), before + 1, 'No idle retries after the peer edit');
  }
  await review(2);
  console.log(name, 'passed stale destination refusal, peer edit, clear, retry and idle polls');
}
