import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { reportFixture } from '../src/reports/fixture.mjs';
import { exerciseReports } from '../src/reports/journey.mjs';

export function addReports(profile) {
  const file = join(profile, 'workspace.json');
  assert(existsSync(join(profile, '.studio-qa')));
  const index = JSON.parse(readFileSync(file));
  assert.equal(index.version, 4);
  assert.equal(index.chats.length, 0);
  mkdirSync(join(profile, 'chats'), { recursive: true });
  const { workspace, chatId, replyId } = reportFixture(Date.now());
  for (const [key, list] of Object.entries(workspace.fleet)) index.rest.fleet[key].push(...list);
  for (const chat of workspace.conversations) {
    const file = chat.id + '.1.json';
    const data = JSON.stringify(chat);
    writeFileSync(join(profile, 'chats', file), data, { flag: 'wx' });
    index.chats.push({ id: chat.id, file, bytes: Buffer.byteLength(data) });
  }
  writeFileSync(file, JSON.stringify(index));
  return { chatId, replyId };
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
  console.log(name || 'Windows', 'Cost and Time reports passed');
}
