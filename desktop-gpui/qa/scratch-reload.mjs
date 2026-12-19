// Exercise real page replacement while edits are inside the composer's save delay.
// All storage and sessions belong to this disposable loopback origin.
import assert from 'node:assert/strict';
import { chromium, webkit } from 'playwright';
import { installation, largeWorkspace } from '../../tests/large-workspace.ts';
import { pwaFixture, testDevice } from '../relay-client/tests/fixture.mjs';
import { launch, phone } from './phone.mjs';
const { fleet } = largeWorkspace();
const worker = !process.argv.includes('--no-worker');
const phrase = 'AVATAR ToTo Wave';
async function check(engine) {
  const browser = await launch(engine);
  const relay = await pwaFixture();
  const context = await browser.newContext({
    ...phone,
    colorScheme: 'dark',
    reducedMotion: 'reduce',
    serviceWorkers: worker ? 'allow' : 'block',
  });
  const page = await context.newPage();
  const device = testDevice(relay, installation.id);
  const latest = async () => {
    const { drafts } = await device.call('v1/drafts/read', { since: 0 });
    return drafts
      .filter((d) => d.key.startsWith('scratch:'))
      .sort((a, b) => b.updatedAt - a.updatedAt)[0];
  };
  const published = async (check, label) => {
    const end = Date.now() + 20000;
    do {
      if (check(await latest())) return;
      await page.waitForTimeout(100);
    } while (Date.now() < end);
    throw Error(label);
  };

  const name = engine.name();
  const textEntry = async (label) => {
    const edit = page.getByRole('textbox', { name: label, exact: true });
    await edit.focus();
    await page.waitForFunction(
      (label) =>
        document.activeElement?.tagName === 'TEXTAREA' &&
        document.activeElement.getAttribute('aria-label') === label,
      label,
    );
  };
  const wait = async (f, arg) => page.waitForFunction(f, arg, { timeout: 20000 });
  const loaded = async () =>
    wait(() => {
      const s = window.studioFrame;
      return s?.ready && s.controls['composer-text'];
    });
  const selection = async (value, begin = value.length, end = begin) =>
    wait(
      ([value, begin, end]) => {
        const e = document.activeElement;
        return (
          e?.tagName === 'TEXTAREA' &&
          e.value === value &&
          e.selectionStart === begin &&
          e.selectionEnd === end
        );
      },
      [value, begin, end],
    );
  const replace = async (value) => {
    await page.keyboard.press('Control+a');
    await page.keyboard.insertText(value);
    await selection(value);
  };
  try {
    await device.call('v1/state', { revision: 0, workspace: { fleet, conversations: [] } }, 'PUT');

    await page.goto(relay.origin + '/?qa=1');
    await textEntry('Workspace key');
    await page.keyboard.insertText(relay.key);
    await wait(
      () => !document.querySelector('[aria-label="Sign in"]')?.hasAttribute('aria-disabled'),
    );
    await page.getByRole('button', { name: 'Sign in', exact: true }).press('Enter');
    await loaded();
    if (worker) await wait(() => !!navigator.serviceWorker?.controller);
    else assert.equal(await page.evaluate(() => !!navigator.serviceWorker?.controller), false);
    const clusters = ['A', 'e\u0301', '👩🏽‍💻', '東', '京'];
    const joined = clusters.join('');

    // Let each cycle replace its page immediately on the clear, while either
    // the old value or the wrapped replacement can still be in IndexedDB.
    for (let cycle = 1; cycle <= 3; cycle++) {
      await textEntry('Message');
      await page.keyboard.insertText(phrase);
      await selection(phrase);

      await replace(joined);
      for (let i = clusters.length - 1; i >= 0; i--) {
        await page.keyboard.press('Shift+ArrowLeft');
        await selection(joined, clusters.slice(0, i).join('').length, joined.length);
      }
      await page.keyboard.press('ArrowLeft');
      await selection(joined, 0);
      for (let i = 1; i <= clusters.length; i++) {
        await page.keyboard.press('Shift+ArrowRight');
        await selection(joined, 0, clusters.slice(0, i).join('').length);
      }

      await published((d) => d?.text === joined, 'First draft');
      const lines = (joined + ' AVATAR ').repeat(6);
      await page.keyboard.insertText(lines);
      await selection(lines);

      await wait((bytes) => window.studioFrame.draft === bytes, Buffer.byteLength(lines));
      console.log(name, cycle, 'wrapping replacement', Buffer.byteLength(lines));
      await page.keyboard.press('Control+a');
      await page.keyboard.press('Backspace');
      await selection('');
      await wait(() => !window.studioFrame.draft);
      await page.reload();
      await loaded();
      assert.equal(
        await page.evaluate(() => window.studioFrame.draft),
        0,
        'Clearing survives immediate reload',
      );
      await textEntry('Message');
      await selection('');
      await published((d) => d?.cleared, 'Publish the recovered clear');
      await selection('');
    }

    const newer = 'Another draft ' + joined;
    await page.keyboard.insertText(newer);
    await selection(newer);
    await wait((bytes) => window.studioFrame.draft === bytes, Buffer.byteLength(newer));
    await page.reload();
    await loaded();
    assert.equal(
      await page.evaluate(() => window.studioFrame.draft),
      Buffer.byteLength(newer),
      'Recover an unsaved replacement',
    );
    await textEntry('Message');
    await selection(newer);
    await published((d) => d?.text === newer, 'Publish the recovered text');

    const other = await context.newPage();
    await other.goto(relay.origin + '/?qa=1');
    await other.waitForFunction(
      (bytes) => window.studioFrame?.ready && window.studioFrame.draft === bytes,
      Buffer.byteLength(newer),
    );
    await page.bringToFront();
    await textEntry('Message');
    await page.keyboard.press('Control+a');
    await page.keyboard.press('Backspace');
    await selection('');
    await wait(() => !window.studioFrame.draft);
    await page.reload();
    await loaded();
    assert.equal(await page.evaluate(() => window.studioFrame.draft), 0);
    await published((d) => d?.cleared, 'Share the clear with an already open tab');
    await other.waitForFunction(() => window.studioFrame?.ready && !window.studioFrame.draft);
    await other.reload();
    await other.waitForFunction(
      () => window.studioFrame?.ready && window.studioFrame.controls['composer-text'],
    );
    assert.equal(
      await other.evaluate(() => window.studioFrame.draft),
      0,
      'Neither tab can restore the old draft',
    );
    await other.close();

    await scopeIsolation(page, worker);
    await page.reload();
    await loaded();
    assert.equal(
      await page.evaluate(() => window.studioFrame.draft),
      0,
      'Stale and foreign rows cannot enter the composer',
    );
    assert((await latest()).cleared);
    await assertNoJournals(page);
    console.log(
      name,
      worker ? 'worker' : 'no-worker',
      'immediate edit and clear, two tabs, generation and binding isolation',
    );
  } finally {
    await context.close();
    await browser.close();
    await relay.close();
  }
}
// Read only the public binding and generation in this test origin. Neither
// leaves the browser. A stale worker cannot write, and a stale row left by
// a prior document never restores to a newly authenticated workspace.
async function scopeIsolation(page, controlled) {
  await assertNoJournals(page);
  await page.evaluate(async (controlled) => {
    const db = await new Promise((resolve, reject) => {
      const req = indexedDB.open('studio-gpui.relay', 1);
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
    try {
      const read = (key) =>
        new Promise((resolve, reject) => {
          const store = db.transaction('workspace').objectStore('workspace');
          const request = key
            ? store.get(key)
            : store.count(IDBKeyRange.bound(':leaving:', ':leaving;'));
          request.onsuccess = () => resolve(request.result);
          request.onerror = () => reject(request.error);
        });
      const { binding, generation } = JSON.parse(await read(':session'));
      const wrong = [
        { binding, generation: crypto.randomUUID() },
        { binding: { ...binding, instanceId: crypto.randomUUID() }, generation },
        { binding: { ...binding, workspaceId: crypto.randomUUID() }, generation },
      ];
      const data = (scope, drafts) =>
        new TextEncoder().encode(JSON.stringify({ ...scope, drafts }));
      const drafts = [
        {
          key: 'scratch:' + crypto.randomUUID(),
          text: 'Foreign draft',
          updatedAt: Date.now() + 1000,
        },
      ];
      if (controlled) {
        const send = (scope, records) =>
          navigator.serviceWorker.controller.postMessage([
            'studio-gpui.drafts',
            JSON.stringify(scope),
            data(scope, records),
          ]);
        for (const scope of wrong) send(scope, drafts);
        send({ binding, generation }, []);
        const end = Date.now() + 10000;
        while (!(await read()) && Date.now() < end)
          await new Promise((resolve) => setTimeout(resolve, 20));
        if ((await read()) !== 1) throw Error('Only the active session can journal a draft.');
      }
      await new Promise((resolve, reject) => {
        const tx = db.transaction('workspace', 'readwrite');
        for (const scope of wrong)
          tx.objectStore('workspace').add(data(scope, drafts), ':leaving:' + crypto.randomUUID());
        tx.oncomplete = resolve;
        tx.onabort = () => reject(tx.error);
      });
    } finally {
      db.close();
    }
  }, controlled);
}
async function assertNoJournals(page) {
  assert.equal(
    await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          const req = indexedDB.open('studio-gpui.relay', 1);
          req.onerror = () => reject(req.error);
          req.onsuccess = () => {
            const db = req.result;
            const count = db
              .transaction('workspace')
              .objectStore('workspace')
              .count(IDBKeyRange.bound(':leaving:', ':leaving;'));
            db.close();
            count.onsuccess = () => resolve(count.result);
            count.onerror = () => reject(count.error);
          };
        }),
    ),
    0,
    'A committed draft must retire all observed departures',
  );
}
for (const engine of [chromium, webkit]) {
  if (!process.env.STUDIO_TEST_WEB || process.env.STUDIO_TEST_WEB === engine.name())
    await check(engine);
}
