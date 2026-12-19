// MCP pages open on the reading device. Capture Windows launch attempts in
// the disposable probe. Browser handoffs stay in a routed test context.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { preferences } from './preferences.mjs';

const privateFields = /request\.invalid|check=fixture-page|private-route|Approve the route/;

export async function requests(driver) {
  const { name, saved, profile, state, press, type, shot, until, page } = driver;
  const { select, newChat } = preferences(driver);
  if ((await state()).messages) await newChat();
  const id = await select('codex');
  const path = join(profile, 'profiles', 'codex', id, 'fixture.jsonl');
  const decisions = () =>
    readFileSync(path, 'utf8')
      .trim()
      .split('\n')
      .map((line) => JSON.parse(line))
      .filter((row) => row.method === 'page/decision');
  const origin = '[page-request] ' + name;
  const persisted = async (count, status) => {
    const end = Date.now() + 40_000;
    for (;;) {
      try {
        const ws = saved();
        assert(
          !privateFields.test(JSON.stringify(ws)),
          'Keep MCP details out of the saved workspace',
        );
        const chat = ws.chats.find((c) => c.messages[0]?.blocks[0]?.text === origin);
        if (chat?.messages.length === count) {
          const m = chat.messages.at(-1);
          const receipt = m.elicitations?.[0];
          if (receipt?.status === status && (status === 'pending') === (m.status === 'running')) {
            assert.equal(receipt.runId, m.runId);
            assert.equal(receipt.mode, 'url');
            return receipt;
          }
        }
      } catch (error) {
        if (error.code !== 'ENOENT') throw error;
      }
      assert(Date.now() < end, 'Persist a public receipt in state ' + status);
      await pause(100);
    }
  };
  let routed = 0;
  if (page) {
    await page.context().route('https://request.invalid/**', async (route) => {
      assert(!route.request().headers().referer);
      assert.equal(route.request().url(), 'https://request.invalid/route?check=fixture-page');
      routed++;
      await route.fulfill({
        contentType: 'text/html',
        body: '<!doctype html><title>QA page</title>',
      });
    });
    await page.evaluate(() => {
      const open = window.open.bind(window);
      window.pageAttempts = 0;
      window.open = (...args) => {
        window.pageAttempts++;
        if (window.pageAttempts === 1) throw new DOMException('Page unavailable');
        return open(...args);
      };
    });
  }
  const attempts = async () =>
    page ? page.evaluate(() => window.pageAttempts) : (await state()).pageLaunches;
  const answered = ['accepted', 'declined', 'cancelled', 'cancelled'];
  const seen = new Set();
  const publicReceipts = [];
  let previous;
  for (const [index, action] of ['continue', 'decline', 'cancel', 'stop'].entries()) {
    await type(index ? origin + ' ' + action : origin);
    await press('submit');
    const n = (index + 1) * 2;
    await until(
      (s) =>
        s.messages === n &&
        s.reader?.glide === false &&
        s.outcome === 'running' &&
        s.controls['interview-open'] &&
        s.controls['interview-continue'] &&
        s.controls['interview-decline'] &&
        s.controls['interview-cancel'],
      'Load the URL request from its original connection',
      40_000,
    );
    const receipt = await persisted(n, 'pending');
    const visible = await until(
      (s) => s.reader?.glide === false && s.controls['interview-continue'],
      'Finish placing the request below the latest reply',
    );
    const [, top, , height] = visible.reader.bounds;
    for (const control of ['continue', 'decline', 'cancel']) {
      const [, y, , h] = visible.controls['interview-' + control];
      assert(
        y >= top - 1 && y + h <= top + height + 1,
        'Reach ' + control + ' within the conversation',
      );
    }
    assert(!seen.has(receipt.id));
    seen.add(receipt.id);
    assert(
      !privateFields.test(JSON.stringify(await state())),
      'Private values leaked into the frame report',
    );
    if (!index) {
      previous = decisions().length;
      assert.equal(await attempts(), 0);
      await press('interview-continue');
      await pause(450);
      assert((await state()).controls['interview-open']);
      assert.equal(decisions().length, previous);
      await press('interview-open');
      await until(
        (s) => s.controls['interview-error'] && s.controls['interview-open'],
        'Page handoff failed',
      );
      assert.equal(await attempts(), 1);
      await shot('request-refused');
      await press('interview-continue');
      await pause(700);
      assert.equal(decisions().length, previous);
      assert((await state()).controls['interview-open']);
      const popup = page?.context().waitForEvent('page', { timeout: 12_000 });
      await press('interview-open');
      if (popup) {
        const target = await popup;
        try {
          await target.waitForLoadState('domcontentloaded');
          assert.equal(await target.title(), 'QA page');
          assert(await target.evaluate(() => window.opener === null && !document.referrer));
          assert.equal(routed, 1);
        } finally {
          await target.close();
        }
      }
      await until(
        (s) => !s.controls['interview-error'] && s.controls['interview-continue'],
        'Retry opens a local page',
      );
      assert.equal(await attempts(), 2);
      assert.equal(decisions().length, previous);
      await shot('request-opened');
    }
    if (action === 'stop') {
      await pause(700);
      await press('submit');
    } else {
      await press('interview-' + action);
    }
    await until(
      (s) =>
        s.messages === n &&
        s.outcome === (action === 'stop' ? 'cancelled' : 'complete') &&
        !s.controls['interview-open'] &&
        !s.saving,
      'Close the request through ' + action,
      40_000,
    );
    const last = await persisted(n, answered[index]);
    assert.equal(last.id, receipt.id);
    assert(last.revision > receipt.revision);
    publicReceipts.push(last);
    assert.equal(await attempts(), 2);
    if (action !== 'stop')
      assert.deepEqual(
        decisions()
          .slice(previous)
          .map((r) => r.action),
        ['accept', 'decline', 'cancel'].slice(0, index + 1),
      );
  }
  assert.equal(new Set(publicReceipts.map((r) => r.runId)).size, 4);
  await shot('request-expired');
  console.log(
    name,
    'passed explicit MCP page failure, local retry, Continue, decline, cancel, stop and private receipt checks',
  );
}
