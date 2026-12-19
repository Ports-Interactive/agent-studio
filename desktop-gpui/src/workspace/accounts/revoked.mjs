// Only the staged terminal fixture can enter this test. A permission and
// a saved connection have different lifetimes, including during startup.
import assert from 'node:assert/strict';
import { closeSync, existsSync, openSync, readFileSync } from 'node:fs';
import { setTimeout as pause } from 'node:timers/promises';
import { join } from 'node:path';

export async function holdTerminalDraft(driver, choose, row) {
  const { profile, saved, press, type, input, shot, until, shutdown, start } = driver;
  assert(existsSync(join(profile, '.studio-qa')));
  assert(row.terminalLogin && row.id);
  const prior = saved().chats[0].id;
  const path = join(profile, 'drafts.json');
  let draft = 'Keep this terminal draft';
  const pending = () =>
    existsSync(path)
      ? JSON.parse(readFileSync(path, 'utf8')).drafts.find((d) => d.text === draft)
      : undefined;
  const turns = () =>
    readFileSync(join(profile, 'terminal-test-home', '.codex', 'fixture.jsonl'), 'utf8')
      .trim()
      .split('\n')
      .filter((line) => JSON.parse(line).method === 'turn/start').length;
  const count = turns();
  const showList = async () => {
    await press('connections');
    await until((s) => s.page === 'Connections' && !s.panel, 'Manage the staged terminal');
  };
  const showChat = async () => {
    await choose('exit-connections');
    await until((s) => s.page === 'Chats' && !s.panel && !s.saving, 'Return to the active draft');
  };
  const open = async (id) => {
    const current = driver.state();
    // The previous desktop's completed chat moves to History on restart.
    // The retained draft stays in Active.
    if (!current.controls['open-' + id]) {
      await press(current.navigation.history ? 'Active' : 'History');
    }
    await press('open-' + id);
  };
  const openPrior = async () => {
    await open(prior);
    await until(
      (s) => s.messages > 0 && !s.composition.scratch && !s.panel,
      'Preserve the saved chat',
    );
    await showList();
  };
  await showList();
  await choose('chat-' + row.id);
  await until(
    (s) =>
      s.page === 'Chats' &&
      s.balance.selected === row.id &&
      !s.panel &&
      s.composition.scratch &&
      s.auth === 'ready',
    'Start on the terminal login',
  );
  await press('composer-text');
  await type(draft);
  await until(
    (s) =>
      s.draft === draft.length &&
      s.composition.send &&
      !s.saving &&
      s.usage.available &&
      s.usage.cache &&
      !s.usage.checking &&
      pending()?.scratch.settings.connectionId === row.id,
    'Save the terminal draft',
  );
  if (process.argv.includes('--draft-contention')) {
    assert.equal(process.platform, 'win32');
    const original = readFileSync(path);
    // A Windows reader can deny replacement even when sharing reads.
    // Keep it open long enough for the normal Retry action to appear.
    const reader = openSync(path, 'r');
    try {
      await type('!');
      const stopped = await until(
        (s) => s.failedSave && !s.error && !s.saving && s.controls['save-again'],
        'Report a denied draft replacement',
      );
      assert.equal(stopped.draft, draft.length + 1);
      assert.equal(stopped.balance.selected, row.id);
      assert.equal(turns(), count);
      assert.deepEqual(readFileSync(path), original);
      await shot('terminal-draft-retry');
    } finally {
      closeSync(reader);
    }
    await press('save-again');
    draft += '!';
    const deadline = Date.now() + 10000;
    for (;;) {
      const current = await until(
        (s) => !s.error && (s.failedSave || (!s.saving && s.draft === draft.length)),
        'Retry the refused draft write',
      );
      assert.equal(current.balance.selected, row.id);
      if (!current.failedSave) break;
      if (Date.now() > deadline) assert.fail('Draft did not save after releasing the old reader');
      await pause(30);
    }
    assert.equal(pending().scratch.settings.connectionId, row.id);
    assert.equal(turns(), count);
    console.log(
      'Draft Retry preserved the previous file and saved the complete edit after releasing an open reader',
    );
  }
  const previous = pending();
  const draftId = previous.key.slice('scratch:'.length);
  const verify = async (enabled) => {
    const state = await until(
      (s) =>
        s.page === 'Chats' &&
        !s.panel &&
        s.draft === draft.length &&
        s.composition.scratch &&
        !s.saving &&
        s.available === (enabled ? 5 : 4) &&
        (enabled ? s.auth === 'ready' && s.models > 0 : s.auth !== 'ready'),
      enabled
        ? 'Restore the explicitly authorized login'
        : 'Keep the pending draft on the disabled login',
    );
    assert.equal(state.balance.selected, row.id);
    assert.equal(state.composition.send, enabled);
    assert(!state.balance.following && !state.running);
    if (!enabled) {
      assert.equal(state.models, 0);
      assert(
        !state.usage.live && !state.usage.available,
        'Revoked login retained an account reading',
      );
      await until(
        (s) => s.usage.cache && !s.usage.checking && !s.usage.available,
        'Forget saved readings for the revoked login',
      );
    } else {
      await until(
        (s) => s.usage.available && s.usage.cache && !s.usage.kept && !s.usage.checking,
        'Use fresh readings after an explicit grant',
      );
    }
    assert.equal(turns(), count);
    assert.equal(pending().key, previous.key);
    assert.deepEqual(pending().scratch, previous.scratch);
  };
  return {
    async revoked() {
      await showChat();
      await verify(false);
      await press('submit');
      await shot('revoked-terminal-draft');
      await verify(false);
      await shutdown();
      await start({ revoked: row.id, draft: draft.length });
      await verify(false);
      await shot('revoked-terminal-restart');
      await openPrior();
    },
    async restored() {
      await showChat();
      await open(draftId);
      await verify(true);
      await shot('revoked-terminal-restored');
      await press('composer-text');
      input('selectall');
      input('backspace');
      await until((s) => !s.draft && !s.saving && !pending(), 'Discard this synthetic draft');
      assert.equal(turns(), count);
      await openPrior();
      console.log(
        'Terminal revocation and restart preserved the original unsent draft until explicit regrant',
      );
    },
  };
}
