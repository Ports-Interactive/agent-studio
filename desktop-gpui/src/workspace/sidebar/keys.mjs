// Actual window focus through Windows UI Automation or the GPUI Web
// accessibility bridge. Use only the disposable relay in workspace-native.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';
import { client } from '../../../qa/native-access.mjs';
import { searchFields } from './search-fields.mjs';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';

const row = (c) => 'open-' + c.id;
const close = (c) => 'dismiss-chat-' + c.id;
const names = ['one', 'two', 'three'];

async function eventually(check, reason) {
  const end = Date.now() + 20_000;
  do {
    const result = await check();
    if (result) return result;
    await pause(130);
  } while (Date.now() < end);
  throw Error(reason);
}

async function seed(service) {
  const peer = testDevice(service);
  const { revision, meta } = await eventually(async () => {
    const { revision } = await peer.call('v1/state/revision');
    if (revision < 1) return;
    const { meta } = await peer.call('v1/state/meta');
    if (meta.fleet?.connections.length && meta.appSessions?.length) return { revision, meta };
  }, 'Wait for the isolated Windows host and session');
  const account = meta.fleet.accounts.find((a) => a.provider === 'codex');
  const connection = meta.fleet.connections.find((c) => c.accountId === account?.id);
  assert(connection, 'Synthetic desktop account');
  const settings = {
    connectionId: connection.id,
    provider: 'codex',
    model: 'gpt-5.4',
    reasoning: 'high',
    instructions: '',
  };
  const now = Date.now();
  const at = (minutes) => new Date(now - minutes * 60_000).toISOString();
  const chats = (archived) =>
    names.map((suffix, i) => {
      const createdAt = at((archived ? 45 : 25) + i);
      return {
        id: randomUUID(),
        title: (archived ? 'Due ' : 'Keys ') + suffix,
        titleStatus: 'generated',
        settings,
        archived,
        createdAt,
        updatedAt: createdAt,
        messages: [
          {
            id: randomUUID(),
            role: 'user',
            status: 'complete',
            createdAt,
            blocks: [{ type: 'markdown', text: 'Read this entry.' }],
          },
        ],
      };
    });
  const active = chats(false);
  const due = chats(true);
  meta.snoozes = [
    ...(meta.snoozes ?? []),
    ...due.map((c, i) => ({
      conversationId: c.id,
      lastMessageId: c.messages[0].id,
      at: at(8 + i),
    })),
  ];
  const patch = await peer.call('v1/state/patch', { revision, meta, upsert: [...active, ...due] });
  assert(!patch.conflict, 'No simultaneous edits when seeding the fixture');
  return {
    active,
    due,
    async verify() {
      await eventually(async () => {
        const { meta } = await peer.call('v1/state/meta');
        const kept = meta.snoozes.filter((r) => due.some((chat) => chat.id === r.conversationId));
        if (
          kept.length !== 1 ||
          kept[0].conversationId !== due[1].id ||
          Date.parse(kept[0].at) < now
        )
          return false;
        return true;
      }, 'Persist both dismissals and the rescheduled middle reminder');
    },
  };
}

async function exercise({ relay, page, until, state, shot, press, type, focus, focused, key }) {
  const f = await seed(relay);
  const [one, two, three] = f.active;
  const panel = 'Active conversations';
  const all = (s) =>
    f.active.every((c) => s.controls[row(c)]) && f.due.every((c) => s.controls[close(c)]);
  if (page) await press('open-nav');
  const start = await until(all, 'Three chats and three due reminders', 35_000);
  for (const list of [f.active.map(row), f.due.map(close)]) {
    const positions = list.map((k) => start.controls[k][1]);
    assert(positions[0] < positions[1] && positions[1] < positions[2], 'Rendered order');
  }
  await press(row(one));
  await until((s) => s.messages === 1 && !s.drawer, 'Open the first active chat');
  const draft = 'Keep this draft';
  if (!page) await press('composer-text');
  await type(draft);
  if (page) await press('open-nav');
  const s = await until(all, 'Return from the composer to the same list');
  const current = async () => {
    if (!page) return;
    assert.equal(
      await page.getByRole('button', { name: one.title, exact: true }).getAttribute('aria-current'),
      'page',
    );
    assert.equal(
      await page.getByRole('button', { name: two.title, exact: true }).getAttribute('aria-current'),
      null,
    );
  };
  await current();
  await shot('sidebar-keys-start');
  // The keyboard cursor may be on a different chat than the open one.
  // Move down the list, then back up, without replacing the active draft.
  await focus(two.title);
  await key('Shift+F10');
  await until((t) => t.panel && t.controls.delete, 'Open the focused chat menu');
  await key('Escape');
  await until((t) => !t.panel, 'Leave the menu');
  await focused(two.title);
  for (const [target, next] of [
    [two, three],
    [three, one],
    [one, null],
  ]) {
    await key('Tab');
    await focused('Move ' + target.title + ' to history');
    if (target === two) {
      await shot('sidebar-keys-archive');
      await key('Shift+Tab');
      await focused(two.title);
      await key('Tab');
      await focused('Move ' + target.title + ' to history');
    }
    if (target === three) await press('archive-' + target.id);
    else await key('Enter');
    const after = await until(
      (t) => !t.controls[row(target)] && !t.panel && !t.navigation.history && (!page || t.drawer),
      'Archive ' + target.title,
    );
    if (!page || target !== three) await focused(next?.title ?? 'Active');
    // Touch drops browser AX tracking. The next Tab must still start at
    // the same replacement inside GPUI and reach Archive on Keys one.
    if (next) {
      assert.equal(after.session, s.session);
      assert.equal(after.draft, draft.length);
    } else {
      await until((t) => !t.messages && !t.draft, 'A fresh standalone chat after the last archive');
    }
  }
  await key('Tab');
  await focused(panel);
  await key('Tab');
  await focused('Open');
  for (const [i, c] of f.due.entries()) {
    await key('Tab');
    await focused('Snooze again');
    if (i !== 1) {
      await key('Tab');
      await focused('Close');
    }
    await key('Enter');
    await until((t) => !t.controls[close(c)] && (!page || t.drawer), 'Dismiss ' + c.title);
    await focused(i === 2 ? 'Active' : 'Open');
  }
  await until((t) => t.controls['nav-empty'] && !t.saving, 'No rows remain in Active');
  await f.verify();
  await shot('sidebar-keys-empty');
  await key('ArrowRight');
  await focused('History');
  await until(
    (t) => t.navigation.history && t.controls[row(one)],
    'Visit the archived conversations',
  );
  if (!page) {
    const kept = f.due[1];
    await until((t) => t.controls[row(kept)], 'Locate rescheduled chat');
    await focus(kept.title + ', snoozed');
    await key('Shift+F10');
    await until((t) => t.panel && t.controls.snoozes, 'Open its context menu');
    await press('snoozes');
    await until((t) => !t.panel && t.navigation.history, 'Cancel the snooze in History');
    await focused(kept.title);
  }
  await press(row(one));
  await until(
    (t) => !t.drawer && t.messages === 1 && t.draft === draft.length,
    'Restore the unsent draft of the archived chat',
  );
  assert.equal((await state()).messages, 1);
  await shot('sidebar-keys-reopened');
  return { one: row(one), two: row(two), title: two.title, draft: draft.length };
}

export async function nativeKeys(driver) {
  assert(await driver.focused(), 'The disposable hidden desktop owns focus');
  const run = client(driver);
  run('activate');
  const focused = async (name) => {
    const matches = run().controls.filter((c) => c.focused);
    assert.deepEqual(
      matches.map((c) => c.name),
      [name],
      'Windows UIA focus on ' + name,
    );
    assert(matches[0].enabled && matches[0].visible, 'Focused item remains actionable');
  };
  const fixture = await exercise({
    ...driver,
    focus: async (name) => {
      run('focus', name);
      await focused(name);
    },
    focused,
    key: async (key) => {
      const action = {
        Tab: 'tab',
        'Shift+Tab': 'backtab',
        Enter: 'enter',
        ArrowRight: 'right',
        'Shift+F10': 'menu',
        Escape: 'escape',
      }[key];
      assert(action);
      driver.input(action);
    },
  });
  await searchFields({ ...driver, focused, fixture });
  console.log('Windows sidebar archive, reminder and draft keyboard journey passed');
}

export async function viewerKeys(driver) {
  const { page, name } = driver;
  const focused = async (label) => {
    try {
      await page.waitForFunction(
        (value) => document.activeElement?.getAttribute('aria-label') === value,
        label,
        { timeout: 7000 },
      );
    } catch (error) {
      const target = await page.evaluate(() => document.activeElement?.getAttribute('aria-label'));
      throw Error(name + ' expected focus ' + label + ', got ' + target, { cause: error });
    }
  };
  const fixture = await exercise({
    ...driver,
    focus: async (label) => {
      await page.getByRole('button', { name: label, exact: true }).focus();
      await focused(label);
      await page.evaluate(
        () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
      );
    },
    focused,
    key: (key) => page.keyboard.press(key),
  });
  await searchFields({ ...driver, focused, fixture });
  console.log(name, 'sidebar archive, reminder and draft keyboard journey passed');
}
