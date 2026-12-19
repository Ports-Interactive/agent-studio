import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { sharedSchema } from '../../src/lib/sync.ts';
import { reportFixture } from '../src/reports/fixture.mjs';
import { exerciseReports } from '../src/reports/journey.mjs';
import { scroller } from './scroll.mjs';

export function addReports(profile) {
  const { workspace, chatId, replyId } = reportFixture(Date.now());
  // This is an account-wide observation and deliberately differs from
  // per-reply spend. Preserve a one-millionth-credit change and a billing reset.
  const reply = workspace.conversations.find((c) => c.id === chatId).messages.at(-1);
  assert.equal(reply.id, replyId);
  const end = Math.floor(Date.parse(reply.createdAt) / 1000);
  reply.accountUsage = {
    version: 1,
    revision: 2,
    runId: reply.runId,
    before: {
      checkedAt: end - 600,
      windows: [],
      balance: 25.000001,
      extraUsed: 13.5,
      currency: 'USD',
    },
    after: { checkedAt: end, windows: [], balance: 25, extraUsed: 11, currency: 'USD' },
  };
  const measured = workspace.conversations.find((chat) => chat.settings.provider === 'codex');
  assert(measured);
  Object.assign(measured.messages.at(-1).usage, {
    sessionCostUsd: 10.000001,
    sessionCredits: 250.000025,
  });
  stageHistory(profile,workspace);
  return { chatId, replyId, measured: measured.id };
}

export function stageHistory(profile,workspace) {
  const file = join(profile, 'workspace.json');
  assert(existsSync(join(profile, '.studio-qa')));
  const index = JSON.parse(readFileSync(file));
  assert.equal(index.version, 4);
  assert.equal(index.chats.length, 0);
  mkdirSync(join(profile, 'chats'), { recursive: true });
  // Validate with the actual 1.x relay before pairing the disposable desktop.
  sharedSchema.parse(workspace);
  for (const [key, list] of Object.entries(workspace.fleet)) index.rest.fleet[key].push(...list);
  for (const chat of workspace.conversations) {
    const file = chat.id + '.1.json';
    const data = JSON.stringify(chat);
    writeFileSync(join(profile, 'chats', file), data, { flag: 'wx' });
    index.chats.push({ id: chat.id, file, bytes: Buffer.byteLength(data) });
  }
  writeFileSync(file, JSON.stringify(index));
}

export async function reports({ sample, until, press, state, click, input, shot, page, name }) {
  const mobile = !!page;
  const { chatId, replyId } = sample;
  const nav = async () => {
    if (mobile && !(await state()).drawer) await press('open-nav');
  };
  const rect = async (id) => {
    await until((s) => s.controls[id], 'Locate ' + id);
    return (await state()).controls[id];
  };
  async function point(id, x, y) {
    const [left, top, width, height] = await rect(id);
    const a = left + x * width,
      b = top + y * height;
    const s = await state();
    assert(a > 0 && b > 0 && a < s.width && b < s.height, id + ' outside viewport ' + a + ' ' + b);
    if (mobile) await page.touchscreen.tap(a, b);
    else await click(a, b);
  }
  async function scroll(id, end) {
    const [left, top, width, height] = await rect(id);
    const x = left + width / 2,
      y = top + height / 2;
    const dy = end === 'bottom' ? 2600 : -2600;
    if (!mobile) input('wheel', x, y, dy > 0 ? -12000 : 12000);
    else {
      await page.mouse.move(x, y);
      if (name === 'chromium') await page.mouse.wheel(0, dy);
      else
        await page.evaluate(
          ({ x, y, dy }) => {
            document.elementFromPoint(x, y).dispatchEvent(
              new WheelEvent('wheel', {
                clientX: x,
                clientY: y,
                deltaY: dy,
                bubbles: true,
                cancelable: true,
              }),
            );
          },
          { x, y, dy },
        );
    }
  }
  let clipboard;
  if (mobile) {
    await page.evaluate(() => {
      window.copiedReport = [];
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: {
          writeText: async (text) => window.copiedReport.push(text),
        },
      });
    });
    clipboard = {
      read: () => page.evaluate(() => window.copiedReport.at(-1)),
      deny: () =>
        page.evaluate(() => {
          navigator.clipboard.writeText = async () => {
            throw Error('Test denial');
          };
        }),
    };
  }
  await exerciseReports({
    openCost: async () => {
      await nav();
      await press('account-usage');
      await until((s) => s.panel && s.controls['cost-report'], 'Report action');
      await press('cost-report');
    },
    closeCost: () => press('exit-cost'),
    openTime: async () => {
      if (!(await state()).controls['time-report-' + replyId]) {
        await nav();
        await press('History');
        await until(
          (s) =>
            s.navigation?.history &&
            Object.keys(s.controls).some((id) => id.startsWith('open-') && id !== 'open-nav'),
          'Archived chats',
        );
        const buttons = (await state()).controls;
        if (
          !buttons['open-' + chatId] ||
          buttons['open-' + chatId][1] > (await state()).height - 65
        ) {
          const row = Object.keys(buttons).find(
            (id) => id.startsWith('open-') && id !== 'open-nav',
          );
          await scroll(row, 'bottom');
          await until(
            (s) => s.controls['open-' + chatId]?.[1] < s.height - 65,
            'Scrolled to the timed chat',
          );
        }
        await press('open-' + chatId);
      }
      await until((s) => !s.drawer && s.controls['time-report-' + replyId], 'Hydrated timed chat');
      // The first virtual row measurement is followed by bottom anchoring and drawer closure.
      await shot('timed-chat');
      const control = 'time-report-' + replyId;
      console.log('Time action', name, (await state()).controls[control]);
      await point(control, 0.5, 0.5);
    },
    until,
    press,
    point,
    scroll,
    shot,
    mobile,
    clipboard,
    keyboard: mobile ? undefined : (key) => input(key),
  });
  // Expand a real recorded response after closing the standalone dialog.
  // Disclosure layout may push its upper controls outside the viewport.
  const scrollChat = scroller({
    state: async () => ({ controls: { chat: (await state()).reader.bounds } }),
    page,
    input,
  }, 'chat');
  const reveal = async (control) => {
    for (let attempt = 0; attempt < 8; attempt++) {
      const [, y, , h] = await rect(control);
      const [, top, , height] = (await state()).reader.bounds;
      if (y >= top && y + h < top + height) return;
      await scrollChat(y - top - height * 0.18);
    }
    assert.fail('Could not reveal ' + control);
  };
  await reveal('time-' + replyId);
  await point('time-' + replyId, 0.5, 0.5);
  const summary = 'reply-report-' + replyId;
  await until((s) => s.controls[summary] && s.controls['work-Receipt-' + replyId],
    'Open the timing breakdown and receipt for one response');
  await reveal(summary);
  // Opening keeps the user's reading position. Read down to the last
  // timing row, keeping Open report and every share in view together.
  for (let attempt = 0; attempt < 8; attempt++) {
    const [, bottom] = await rect('work-Receipt-' + replyId);
    const [, top, , height] = (await state()).reader.bounds;
    if (bottom < top + height) break;
    await scrollChat(bottom - top - height + 30);
  }
  const [, top, , height] = (await state()).reader.bounds;
  assert((await rect(summary))[1] >= top, 'Open report visible');
  assert((await rect('work-Receipt-' + replyId))[1] < top + height, 'Time shares visible');
  await shot('time-breakdown');
  if (page) {
    const group = page.getByRole('group', { name: 'Time by what the agent waited on' });
    await group.first().waitFor();
    const rows = await group.first().textContent();
    assert(rows.includes('Commands · 6m 0s · 60%') && rows.includes('Thinking · 2m 30s · 25%'),
      'Expected command and thinking time and shares: ' + rows);
  }
  await point(summary, 0.5, 0.5);
  await until((s) => !s.reports?.busy && s.reports?.time?.ms === 600000 &&
    !s.reports.time.whole && s.reports.time.parts === 5, 'The summary opens this exact response');
  await press('report-close');
  await until((s) => s.reports?.page === 'Closed' && s.controls[summary],
    'The expanded response survives closing the full report');
  const toggle = 'account-changes-' + chatId + '-' + replyId;
  const rows = 'account-readings-' + chatId + '-' + replyId;
  await reveal(toggle);
  assert(!(await state()).controls[rows], 'Account observations start collapsed.');
  await point(toggle, 0.5, 0.5);
  await until((s) => s.controls[rows], 'Open the recorded account observations');
  await reveal(rows);
  const [x, y, w, h] = await rect(rows);
  const view = await state();
  assert(
    x >= 0 && x + w <= view.width + 1 && y >= 0 && y + h <= view.height + 1,
    'Observation rows visible',
  );
  await shot('account-observations');
  if (page) {
    const group = page.getByRole('group', { name: 'Account observations' }).first();
    await group.waitFor();
    const reading = await group.textContent();
    for (const value of [
      'Account credit balance',
      '-0.000001 credits',
      'Account extra usage',
      '−$2.50',
      'Other chats may contribute to these account changes.',
    ])
      assert(reading.includes(value), 'Missing account observation ' + value);
    assert(/\d+:\d\d:\d\d.+–.+\d+:\d\d:\d\d/.test(reading), 'Both local times include seconds.');
  }
  await reveal(toggle);
  await point(toggle, 0.5, 0.5);
  await until(
    (s) => s.controls[toggle] && !s.controls[rows] && s.controls[summary],
    'Collapsing observations leaves the receipt open',
  );
  console.log(
    name || 'Windows',
    'Shared account observations, credit precision and extra usage passed',
  );
  // Capture a partial Claude session first. An account ledger observation
  // cannot substitute for unreported token and cost readings.
  const panelScroll = scroller({ state, page, input }, 'panel-scroll');
  async function openSpend(tag, expected, labels) {
    await press('usage-strip');
    await until(
      (s) => s.panel && s.controls['chat-spend'] && s.controls['panel-scroll'] && s.usage.chatSpend,
      'Selected chat spend for ' + tag,
    );
    assert.deepEqual((await state()).usage.chatSpend, expected);
    if (tag === 'codex') {
      await until((s) => s.usage.spendLimits === 1, 'Weekly limit attribution for this chat');
    }
    const end = Date.now() + 15000;
    for (;;) {
      const [, y, , h] = await rect('chat-spend');
      const [, top, , height] = await rect('panel-scroll');
      if (y >= top && y + h <= top + height + 0.25) break;
      assert(Date.now() < end, 'Reveal selected spend for ' + tag);
      await panelScroll(y + h / 2 - top - height / 2);
    }
    await shot('chat-spend-' + tag);
    if (page) {
      const group = page.getByRole('group', { name: 'Chat usage and spend' }).first();
      await group.waitFor();
      const text = await group.textContent();
      for (const label of labels) assert(text.includes(label), 'Missing ' + label + ' in ' + text);
      assert.equal(text.includes('Incomplete readings'), expected.partial);
      assert.equal(text.includes('Estimated credits'), tag === 'codex');
    }
    await press('close-panel');
    await until((s) => !s.panel && !s.usage.chatSpend, "Leave only this panel's readings");
  }
  await openSpend(
    'claude',
    { input: null, output: null, cost: null, credits: null, partial: true },
    ['Input tokens', 'Output tokens', 'Estimated cost (USD)', 'Not reported'],
  );
  await nav();
  if (!(await state()).navigation.history) await press('History');
  const target = 'open-' + sample.measured;
  await until(
    (s) => s.navigation?.history && Object.keys(s.controls).some((id) => id.startsWith('open-') && id !== 'open-nav'),
    'Return to archived chats',
  );
  const history = await state();
  const [, tabs, , tabHeight] = history.controls.History;
  const topEdge = tabs + tabHeight;
  if (!history.controls[target] || history.controls[target][1] < topEdge) {
    // Only the last history rows are mounted after opening the timed chat.
    // Scroll from a mounted row and let the newly visible rows be measured.
    const row = Object.keys(history.controls).find(
      (id) => id.startsWith('open-') && id !== 'open-nav' && history.controls[id][1] >= topEdge,
    );
    assert(row);
    await scroll(row, 'top');
  }
  await until(
    (s) => s.controls[target]?.[1] >= topEdge && s.controls[target][1] < s.height - 60,
    'Measured conversation in view',
  );
  await press(target);
  await until(
    (s) => !s.drawer && s.provider === 'codex' && s.controls['usage-strip'],
    'Hydrated Codex conversation',
  );
  await openSpend(
    'codex',
    { input: 1000, output: 100, cost: 10.000001, credits: 250.000025, partial: false },
    ['$10.000001', '250.000025', 'Weekly limit used', '4%'],
  );
  console.log(
    name || 'Windows',
    'Chat spend, partial status, account attribution and session credits passed',
  );
  console.log(name || 'Windows', 'Cost, inline time and full time reports passed');
}
