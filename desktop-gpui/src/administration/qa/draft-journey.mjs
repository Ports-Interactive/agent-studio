// Isolated profiles, synthetic drafts and the same local relay as workspace-native.
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';

async function wait(probe, what, ms = 22000) {
  const deadline = Date.now() + ms;
  while (!(await probe())) {
    assert(Date.now() < deadline, what);
    await pause(85);
  }
}

export function exchange(relay, chat) {
  const { call } = testDevice(relay);
  return async (expected) => {
    const response = await call('v1/drafts/read', { since: 0 });
    const row = response.drafts.find((d) => d.key === 'chat:' + chat);
    return expected ? row?.text === expected : row?.cleared === true;
  };
}

export async function nativeDrafts({
  relay,
  press,
  saved,
  input,
  type,
  profile,
  until,
  show,
  focus,
}) {
  const id = saved().chats[0].id;
  const stored = exchange(relay, id);
  const path = join(profile, 'drafts.json');
  const local = () =>
    existsSync(path) &&
    JSON.parse(readFileSync(path, 'utf8')).drafts.find((d) => d.key === 'chat:' + id);
  const text = 'Minimized';
  await until((s) => s.sync.synced && !s.saving && !s.draft, 'Ready to edit on Windows');
  await press('composer-text');
  await type(text);
  try {
    await show(7);
    await wait(() => local()?.text === text, 'Persist a draft when minimized');
    await wait(() => stored(text), 'Exchange the minimized draft');
  } finally {
    await show(9);
    await focus();
  }
  await until((s) => s.draft === text.length && !s.saving, 'Restore the Windows composer');
  await press('composer-text');
  input('selectall');
  input('backspace');
  await until((s) => !s.draft && !s.saving, 'Clear the Windows draft');
  await wait(() => stored(''), 'Exchange the clear before pairing viewers');
  assert(!local());
  console.log('desktop passed minimized draft save, restore and exchange');
}

export async function editor(page, id, chats = 1) {
  const state = () => page.evaluate(() => window.studioFrame);
  const until = (predicate, what) =>
    wait(
      async () => {
        const s = await state();
        return s && predicate(s);
      },
      what,
      45000,
    );
  const press = async (control) => {
    await until((s) => s.controls?.[control], 'Find ' + control);
    const [x, y, width, height] = (await state()).controls[control];
    await page.touchscreen.tap(x + width / 2, y + height / 2);
  };
  await until(
    (s) => s.ready && s.chats === chats && s.available === 4 && !s.saving,
    'Resume the same paired workspace',
  );
  if (chats > 1 || (await state()).messages !== 2) {
    await press('open-nav');
    await press('open-' + id);
  }
  await until(
    (s) => !s.drawer && s.messages === 2 && !s.saving && !s.loadingChat,
    'Open the paired composer',
  );
  const write = async (text) => {
    if ((await state()).controls.expand) {
      await press('expand');
      await until((s) => !s.controls.expand, 'Expand the composer');
    }
    const [, y] = (await state()).controls.submit;
    await page.touchscreen.tap(105, y - 29);
    if ((await state()).draft) await page.keyboard.press('Control+a');
    if (text) await page.keyboard.insertText(text);
    else await page.keyboard.press('Backspace');
    await until((s) => s.draft === text.length, 'Enter a new draft');
  };
  // Only inspect the synthetic chat's draft, never other storage or browser sessions.
  const cached = (expected) =>
    page.evaluate(
      async ({ id, expected }) => {
        if (location.hostname !== '127.0.0.1') throw Error('Expected a disposable relay');
        const db = await new Promise((resolve, reject) => {
          const request = indexedDB.open('studio-gpui.relay', 1);
          request.onsuccess = () => resolve(request.result);
          request.onerror = () => reject(request.error);
        });
        try {
          const tx = db.transaction('workspace', 'readonly');
          const op = tx.objectStore('workspace').get(':draft:chat:' + id);
          const bytes = await new Promise((resolve, reject) => {
            tx.oncomplete = () => resolve(op.result);
            tx.onabort = () => reject(tx.error);
          });
          if (!bytes) return false;
          const draft = JSON.parse(new TextDecoder().decode(bytes));
          return expected ? draft.text === expected : draft.cleared === true;
        } finally {
          db.close();
        }
      },
      { id, expected },
    );
  return { write, cached, until };
}

// Hold the actual debounce timer. This distinguishes a lifecycle flush from
// simply waiting for the next delayed save, independently of machine load.
async function holdSave(page) {
  await page.evaluate(() => {
    const original = window.setTimeout;
    const pending = [];
    window.setTimeout = function (callback, ms, ...args) {
      if (ms === 420) {
        pending.push(() => callback(...args));
        return -1;
      }
      return original.call(window, callback, ms, ...args);
    };
    window.heldDraftTimer = () => pending.length;
    window.releaseDraftTimer = () => {
      window.setTimeout = original;
      for (const run of pending) original.call(window, run, 0);
      delete document.visibilityState;
      document.dispatchEvent(new Event('visibilitychange'));
      window.dispatchEvent(new Event('focus'));
      delete window.heldDraftTimer;
      delete window.releaseDraftTimer;
    };
  });
}
async function leave(page, event) {
  await page.evaluate((event) => {
    if (event === 'visibilitychange') {
      Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'hidden' });
      document.dispatchEvent(new Event(event));
    } else window.dispatchEvent(new Event(event));
  }, event);
}

export async function viewerDrafts({ relay, name, page, desktop, press, shot, until }) {
  const { id } = desktop.saved().chats[0];
  const stored = exchange(relay, id);
  const runs = relay.observeRuns();
  let active = await editor(page, id);
  await until((s) => !s.draft && !s.failedSave, 'Start with a clear composer');
  for (const event of ['visibilitychange', 'pagehide', 'blur']) {
    const text = event + ' ' + name;
    await pause(680);
    await holdSave(page);
    try {
      await active.write(text);
      assert.equal(await page.evaluate(() => window.heldDraftTimer()), 1);
      assert(!(await active.cached(text)), 'A typed edit is awaiting its save');
      await leave(page, event);
      await wait(() => active.cached(text), 'Flush a suspended draft on ' + event, 8500);
      await wait(() => stored(text), 'Exchange after ' + event);
      await desktop.until(
        (s) => s.draft === text.length && !s.saving,
        'Receive the draft on Windows after ' + event,
      );
    } finally {
      await page.evaluate(() => window.releaseDraftTimer?.());
    }
    await active.write('');
    await wait(() => active.cached(''), 'Persist the cleared draft');
    await wait(() => stored(''), 'Exchange the cleared draft');
    await desktop.until((s) => !s.draft && !s.saving, 'Clear on Windows');
  }
  await shot('draft-lifecycle');
  const other = await page.context().newPage();
  const theirs = 'Other tab ' + name,
    mine = 'Changed in the first tab',
    combined = theirs + '\n\n' + mine;
  try {
    await other.goto(relay.origin + '/?qa=1');
    const second = await editor(other, id);
    await second.until((s) => !s.draft, 'Start the other tab from the same clear');
    relay.offline = true;
    await page.evaluate(() => {
      const original = IDBObjectStore.prototype.put;
      window.restoreStorage = () => {
        IDBObjectStore.prototype.put = original;
        delete window.restoreStorage;
      };
      IDBObjectStore.prototype.put = function (value, key) {
        if (this.transaction.db.name === 'studio-gpui.relay' && String(key).startsWith(':draft:'))
          throw new DOMException('Synthetic draft failure', 'QuotaExceededError');
        return original.call(this, value, key);
      };
    });
    await active.write('First edit');
    await until(
      (s) => s.failedSave && s.controls['save-again'],
      'Report the first failed transaction',
    );
    await shot('draft-storage-failure');
    await second.write(theirs);
    await wait(() => second.cached(theirs), 'Save from another offline tab');
    await active.write(mine);
    await until(
      (s) => s.failedSave && s.draft === mine.length && !s.saving,
      'Keep editing during storage failure',
    );
    assert(await second.cached(theirs), 'A failed transaction overwrote the other tab');
    await other.close();
    await page.evaluate(() => window.restoreStorage());
    await press('save-again');
    await until(
      (s) => !s.failedSave && !s.saving && s.draft === combined.length,
      'Merge both writers exactly once on Retry',
    );
    await wait(() => active.cached(combined), 'Durably cache the combined draft');
    await shot('draft-merged');
  } finally {
    relay.offline = false;
    await page.evaluate(() => window.restoreStorage?.());
    if (!other.isClosed()) await other.close();
  }
  await wait(() => stored(combined), 'Receive the merged draft at the relay');
  await desktop.until(
    (s) => s.draft === combined.length && !s.saving,
    'Receive the merged text on Windows',
  );
  await page.reload();
  active = await editor(page, id);
  await until(
    (s) => !s.failedSave && !s.warning && s.draft === combined.length,
    'Recover after reload',
  );
  assert(await active.cached(combined));
  await active.write('');
  await wait(() => stored(''), 'Record a tombstone');
  await desktop.until((s) => !s.draft && !s.saving, 'Receive the final clear');
  await page.reload();
  active = await editor(page, id);
  await until((s) => !s.draft && !s.failedSave, 'Keep the cleared draft gone on reload');
  assert(await active.cached(''));
  assert.deepEqual(runs, []);
  console.log(
    name,
    'passed lifecycle flush, offline two-tab quota recovery, merged draft and durable clear',
  );
}
