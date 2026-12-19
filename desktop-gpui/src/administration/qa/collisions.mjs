// Hold a real PATCH between the editor's durable save and the relay's
// conditional write. A second client commits that chat at the old revision.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';
import { scroller } from '../../../qa/scroll.mjs';

const prompt = (name) => '[history] Sync ' + name;
const matching = (saved, name) =>
  saved().chats.filter((c) => c.messages[0]?.blocks.some((b) => b.text === prompt(name)));
const work = (chat) =>
  chat.messages.map((m) => ({
    id: m.id,
    runId: m.runId,
    status: m.status,
    settings: m.settings,
    blocks: m.blocks,
    plan: m.plan,
    fileChanges: m.fileChanges,
    artifacts: m.artifacts,
  }));

export async function prepareCollisions({ press, send, until, saved }) {
  for (const name of ['chromium', 'webkit', 'desktop']) {
    if (name !== 'chromium') {
      await press('nav-add');
      await until((s) => !s.messages && !s.saving, 'Prepare another independent chat');
    }
    await send(prompt(name));
    await until(
      (s) => s.messages === 2 && s.outcome === 'complete' && !s.saving && !s.running,
      'Create full ' + name + ' conversation',
    );
    const [chat] = matching(saved, name);
    assert(chat.messages[1].fileChanges.edits.length);
    assert(chat.messages[1].blocks.some((b) => b.type === 'activity'));
    assert.equal(chat.settings.instructions, '');
  }
}

export async function interruptedRead({ relay, name, page, until, nextPage, shot }, count) {
  const partial = (s) => s.ready && s.chats === 1 && !s.saving;
  try {
    await until(
      (s) => nextPage.pending && partial(s) && s.sync.left === count - 1,
      'Commit the first conversation before receiving page two',
    );
    await shot('partial-page');
    await page.goto('about:blank');
  } finally {
    nextPage.release();
  }
  const broken = relay.pauseMetadata(true, 'chats');
  try {
    await page.goto(relay.origin + '/?qa=1');
    await until(
      (s) => broken.pending && partial(s),
      'Restore a partial download without the remaining bodies',
      45000,
    );
    broken.dropPage = true;
  } finally {
    broken.release();
  }
  const retry = relay.pauseMetadata(true, 'chats');
  try {
    await until(
      (s) => retry.pending && broken.status === 200 && partial(s) && s.sync.error && s.warning,
      'Reject an omitted body without losing the saved page',
      30000,
    );
    await shot('retry-page');
  } finally {
    retry.release();
  }
  await until(
    (s) =>
      s.chats === count &&
      !s.saving &&
      s.sync.left === 0 &&
      !s.sync.error &&
      !s.warning &&
      s.available === 4,
    'Finish the remaining pages after the retry',
    45000,
  );
  console.log(name, 'passed interrupted incremental download, omitted body and restart');
}

async function panelButton({ press, until, page, input }, id) {
  const start = Date.now();
  for (;;) {
    const s = await until((s) => s.controls[id] && s.controls['panel-scroll'], 'Find ' + id);
    const [, y, , h] = s.controls[id];
    const [x, top, , span] = s.controls['panel-scroll'];
    const middle = y + h / 2;
    if (middle > top + 8 && middle < top + span - 8) return press(id);
    assert(Date.now() - start < 20000, 'Scroll to ' + id);
    const state = () => ({ controls: { gutter: [x + 2, top + 6, 2, span - 12] } });
    await scroller({ state, page, input }, 'gutter')(middle - top - span / 2);
  }
}

export async function collision(driver) {
  const { name, page, press, raw, saved, until, shot, desktop, relay } = driver;
  const local = 'Local edit ' + name,
    theirs = 'Concurrent edit ' + name;
  const before = saved().chats.length;
  const [base] = matching(saved, name);
  const read = (id) =>
    host.call('v1/state/chats', { ids: [id], full: [id] }).then((r) => r.chats[0]);
  const host = testDevice(relay);
  const runs = relay.observeRuns();
  const select = async (id) => {
    if (page) await press('open-nav');
    // Both copies intentionally keep the original message IDs. Wait for a
    // new selection session before using its thread-specific history keys.
    const { session } = await until((s) => s.controls['open-' + id], 'Show the target row');
    await press('open-' + id);
    await until(
      (s) =>
        s.session !== session &&
        !s.drawer &&
        !s.loadingChat &&
        s.messages === 2 &&
        s.controls['time-report-' + base.messages[1].id],
      'Load the selected chat',
    );
  };
  const settled = (s, count) =>
    s.chats === count && !s.saving && s.sync.synced && !s.sync.left && !s.sync.error && !s.running;
  await until((s) => settled(s, before), 'Synchronize initial work', 30000);
  const original = await read(base.id);
  assert.deepEqual(work(original), work(base));
  if (process.argv.includes('--renames')) {
    const { renames } = await import('./renames.mjs');
    return renames(driver, {
      original,
      work,
      copies: () => matching(saved, name),
      read,
      host,
      before,
      settled,
      runs,
    });
  }
  await select(base.id);
  if (page) await press('conversation-actions');
  await press('chat-settings');
  await until((s) => s.panel && s.instructions.dialog?.provider === 'codex', 'Edit this chat');
  await panelButton(driver, 'instruction-text');
  await pause(150);
  await raw(local);
  await pause(180);
  await until((s) => s.instructions.dialog?.valid, 'Allow valid instruction');
  const barrier = relay.pauseMetadata(!!page, 'patch');
  try {
    await panelButton(driver, 'save-panel');
    await until(
      (s) => barrier.pending && !s.saving && !s.panel,
      'Hold the outgoing conditional write after local save',
    );
    if (!page) assert.equal(matching(saved, name)[0].settings.instructions, local);
    const { revision } = await host.call('v1/state/revision');
    const changed = { ...original, settings: { ...original.settings, instructions: theirs } };
    await host.call('v1/state/patch', { revision, upsert: [changed] });
    assert.equal((await read(base.id)).settings.instructions, theirs);
  } finally {
    barrier.release();
  }
  await until(() => barrier.status === 409, 'Reject the first save against the older revision');
  const copies = () => matching(saved, name);
  const all = before + 1;
  await (desktop?.until ?? until)(
    (s) => settled(s, all) && copies().length === 2,
    'Persist the competing edits as two distinct conversations',
    30000,
  );
  await until((s) => settled(s, all), 'Receive the conflict copy', 30000);
  const both = copies();
  const copy = both.find((c) => c.id !== base.id);
  assert(copy);
  assert(copy.title.endsWith(' (conflict copy)'));
  const check = async () => {
    const manifest = await host.call('v1/state/manifest');
    assert.equal(Object.keys(manifest.chats).length, all);
    assert.equal(copies().length, 2);
    for (const c of copies()) {
      const expected = c.id === base.id ? theirs : local;
      assert.equal(c.settings.instructions, expected);
      assert.deepEqual(work(c), work(base));
      const server = await read(c.id);
      assert.equal(server.settings.instructions, expected);
      assert.deepEqual(work(server), work(original));
    }
    assert.equal(relay.counts.get('GET /v1/state') ?? 0, 0);
    assert.deepEqual(runs, []);
  };
  await check();
  if (page) {
    await page.reload();
    await until(
      (s) => s.ready && s.available === 4 && settled(s, all),
      'Reopen both edits after a restart',
      45000,
    );
  }
  await select(copy.id);
  const key = (s, kind) => Object.keys(s.controls).find((k) => k.startsWith('work-' + kind + '-'));
  const open = async (kind) => {
    const frame = await until((s) => key(s, kind), 'Restore ' + kind + ' in the copy');
    await press(key(frame, kind));
    await pause(260);
  };
  await open('History');
  await open('Group');
  await until((s) => key(s, 'Tool'), 'Restore the full history in the conflict copy');
  await shot('conflict-history');
  await check();
  console.log(
    name,
    'passed real conditional write collision, two durable edits and full work in a new copy',
  );
}
