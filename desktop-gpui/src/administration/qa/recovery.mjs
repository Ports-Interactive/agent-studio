import assert from 'node:assert/strict';
import { readdirSync, readFileSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';
import { scroller } from '../../../qa/scroll.mjs';

async function backupRows(page, profile) {
  if (!page) {
    const dir = join(profile, 'exports');
    assert.equal(realpathSync(dir), dir);
    const names = readdirSync(dir).filter((name) => name.endsWith('.json'));
    assert.equal(names.length, 1);
    return JSON.parse(readFileSync(join(dir, names[0]), 'utf8'));
  }
  return page.evaluate(async () => {
    const db = await new Promise((resolve, reject) => {
      const req = indexedDB.open('studio-gpui.relay', 1);
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
    const read = (key) =>
      new Promise((resolve, reject) => {
        const tx = db.transaction('workspace', 'readonly');
        const req = tx.objectStore('workspace').get(':backup:' + key);
        tx.oncomplete = () =>
          resolve(req.result ? JSON.parse(new TextDecoder().decode(req.result)) : null);
        tx.onabort = () => reject(tx.error);
      });
    try {
      const meta = await read('index');
      if (!meta) return null;
      meta.conversations = await Promise.all(meta.conversations.map((id) => read('chat:' + id)));
      return meta;
    } finally {
      db.close();
    }
  });
}

export async function recoverSettings(driver) {
  const { relay, profile, press, state, until, shot, page, saved, type, name = 'desktop' } = driver;
  assert.equal(new URL(relay.origin).hostname, '127.0.0.1');
  const { call } = testDevice(relay);
  const scroll = scroller(driver, 'connections-scroll');
  const choose = async (key) => {
    const started = Date.now();
    for (;;) {
      const { controls } = await until((s) => s.controls[key], 'Show ' + key);
      const [, y, , h] = controls[key];
      const [, top, , height] = controls['connections-scroll'];
      if (y >= top && y + h < top + height) return press(key);
      assert(Date.now() - started < 12000, 'Reach ' + key);
      await scroll(y + h / 2 - top - height / 2);
    }
  };
  const screen = (stage) => shot((page ? '' : 'desktop-') + 'sync-' + stage);
  if (page) await press('open-nav');
  await press('connections');
  await until(
    (s) => s.page === 'Connections' && s.sync?.synced && !s.saving && !s.sync.error && !s.sync.left,
    'Paired and synced',
  );
  if (process.argv.includes('--omitted-fields')) {
    const { omittedSettings } = await import('./older-settings.mjs');
    await omittedSettings({ relay, page, name, call, saved });
  }
  const { meta, chats } = saved();
  assert(chats.length > 0);
  const account = meta.fleet.accounts.find((a) => a.provider === 'codex' && a.name !== 'Codex QA');
  assert(account);
  const connection = meta.fleet.connections.find((c) => c.accountId === account.id);
  assert(connection);
  const accountIn = (fleet) => fleet.accounts.find((a) => a.id === account.id);
  const oldName = account.name;
  const serverName = 'Relay ' + name;
  const local = ' on ' + name;
  const row = chats[0];
  await screen('paired');
  await choose('relay-configure');
  await until((s) => s.panel && s.controls['sign-out'], 'Paired settings');
  await screen('settings');
  await press('close-panel');
  await choose('manage-' + connection.id);
  await until((s) => s.controls['account-name'], 'Edit one account');
  await type(local);
  const concurrent = process.argv.includes('--overlap');
  const instructions = 'Edited on another computer during ' + name;
  const otherEdit = async () => {
    const { meta: other, revision } = await call('v1/state/meta');
    assert.equal(accountIn(other.fleet).name, oldName);
    accountIn(other.fleet).name = serverName;
    other.codexInstructions = instructions;
    return { revision, meta: other };
  };
  if (concurrent) {
    const body = await otherEdit();
    const held = relay.pauseMetadata(Boolean(page));
    try {
      await call('v1/state/patch', body);
      await until(() => held.pending, 'Actor awaiting changed metadata', 40000);
      await press('save-panel');
      await until(
        (s) =>
          page
            ? s.accounts.saving
            : !s.panel &&
              !s.accounts.saving &&
              !s.saving &&
              accountIn(saved().meta.fleet).name.includes(name),
        'Save an edit based on the old metadata during an in-flight poll',
      );
    } finally {
      held.release();
    }
  } else {
    relay.fault = 'hold-sync';
    try {
      await press('save-panel');
      await until(
        (s) => !s.panel && !s.accounts.saving && !s.saving && s.sync.error && !s.sync.fleet,
        'Change saved locally during outage',
      );
      if (!page) assert(accountIn(saved().meta.fleet).name.includes(name));
      await call('v1/state/patch', await otherEdit());
    } finally {
      relay.fault = 'normal';
    }
  }
  await until(
    (s) => s.sync.fleet && s.sync.error && s.controls['relay-recover'],
    'Show settings collision',
    40000,
  );
  await scroll(-2000);
  await screen('conflict');
  await choose('relay-recover');
  await until(
    (s) => s.sync.backup && !s.sync.error && !s.sync.review && !s.sync.fleet && !s.saving,
    'Back up local data and adopt the relay account',
    40000,
  );
  await screen('backup');
  const backup = await backupRows(page, profile);
  assert.equal(backup.version, 3);
  assert(!('drafts' in backup) && !('token' in backup));
  assert.equal(backup.conversations.length, chats.length);
  assert(backup.conversations.some((c) => c.id === row.id && c.title === row.title));
  const restored = accountIn(backup.fleet).name;
  assert(restored.includes(name) && restored !== serverName);
  if (concurrent) assert.equal(backup.codexInstructions, instructions);
  const finalMeta = (await call('v1/state/meta')).meta;
  assert.equal(accountIn(finalMeta.fleet).name, serverName);
  assert.equal(finalMeta.codexInstructions, instructions);
  const deadline = Date.now() + 20000;
  while (accountIn(saved().meta.fleet).name !== serverName) {
    assert(Date.now() < deadline, 'Adopt the relay change on the desktop');
    await pause(100);
  }
  assert(saved().chats.some((c) => c.id === row.id && c.title === row.title));
  await until(() => saved().meta.codexInstructions === instructions, 'Retain remote instructions');
  assert(!(await state()).controls['relay-recover']);
  await choose('exit-connections');
  await until((s) => s.page === 'Chats', 'Return to chat');
  console.log(name, 'passed settings conflict, durable backup, recovery and retained conversation');
}
