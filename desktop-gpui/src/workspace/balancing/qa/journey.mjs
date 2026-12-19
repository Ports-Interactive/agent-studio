import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';

export function balanceAccounts(index) {
  assert.equal(index.version, 4);
  const { accounts, connections } = index.rest.fleet;
  const id = (name) => {
    const account = accounts.find((a) => a.provider === 'codex' && a.name === name);
    assert(account);
    const c = connections.find((c) => c.accountId === account.id);
    assert.equal(c.profile, 'isolated');
    return c.id;
  };
  return { first: id('Codex QA'), second: id('Codex secondary') };
}

export function stageBalance(profile) {
  assert(existsSync(join(profile, '.studio-qa')));
  const index = JSON.parse(readFileSync(join(profile, 'workspace.json'), 'utf8'));
  assert.deepEqual(index.chats, []);
  const { first, second } = balanceAccounts(index);
  assert.equal(index.rest.preferences.connectionByProvider.codex, first);
  assert(!index.rest.preferences.balanceAccounts);
  writeFileSync(
    join(profile, '.balance-qa.json'),
    JSON.stringify({ [first]: [82, 42], [second]: [8, 12] }),
    { flag: 'wx' },
  );
  index.rest.accountColors = index.rest.fleet.accounts
    .map(({ id }, i) => ({
      accountId: id,
      color: ['blue', 'orange', 'violet', 'green'][i],
    }))
    .sort((a, b) => a.accountId.localeCompare(b.accountId));
  writeFileSync(join(profile, 'workspace.json'), JSON.stringify(index));
  return { first, second };
}

// Drive GPUI controls. No writes into the app or the relay after staging.
export async function runBalance({ fixture, press, until, state, shot, saved, type, input, page }) {
  const { first, second } = fixture;
  const name = page ? '' : 'desktop-';
  const master = 'balance-accounts';
  const capture = (id) => shot(name + 'balance-' + id);
  const scroll = async (delta) => {
    const s = await state();
    const height = s.height - 90;
    const point = [s.width * (page ? 0.5 : 0.61), s.height / 2 + 24];
    if (page) {
      await page.evaluate(
        async ({ x, y, dy, height }) => {
          const target = document.elementFromPoint(x, y);
          const step = Math.sign(dy) * Math.min(Math.abs(dy), height * 0.7);
          const origin = y + step / 2;
          const move = (type, offset) =>
            target.dispatchEvent(
              new PointerEvent(type, {
                bubbles: true,
                cancelable: true,
                pointerId: 91,
                pointerType: 'touch',
                isPrimary: true,
                clientX: x,
                clientY: origin - offset,
                buttons: type === 'pointerup' ? 0 : 1,
              }),
            );
          move('pointerdown', 0);
          for (let i = 1; i <= 16; i++) {
            await new Promise(requestAnimationFrame);
            move('pointermove', step * (1 - (1 - i / 16) ** 2));
          }
          await new Promise((r) => setTimeout(r, 120));
          move('pointerup', step);
        },
        { x: point[0], y: point[1], dy: delta, height },
      );
    } else
      input(
        'wheel',
        ...point,
        -120 * Math.sign(delta) * Math.max(1, Math.round(Math.abs(delta) / 63)),
      );
    await pause(340);
  };
  const reveal = async (id, offset = 0.45) => {
    let s = await until((s) => s.controls[id], 'Find ' + id);
    for (let i = 0; i < 16; i++) {
      const [, y, , h] = s.controls[id];
      const dy = y + h / 2 - offset * s.height;
      if (Math.abs(dy) < 45) return;
      const old = y;
      await scroll(dy);
      s = await until((s) => !!s.controls[id], 'Read geometry after scrolling');
      if (Math.abs(s.controls[id][1] - old) < 1) break;
    }
    const [, y, , h] = s.controls[id];
    assert(y > 48 && y + h < s.height, 'Offscreen ' + id + ' at ' + y);
  };
  const nav = async (key, target) => {
    if (page) {
      await press('open-nav');
      await until((s) => s.drawer && s.controls[key], 'Open sidebar');
    }
    await press(key);
    await until((s) => !s.drawer && s.page === target, 'Visit ' + target);
  };
  const settings = async () => {
    await nav('settings', 'Settings');
    await reveal(master, 0.26);
  };
  const chats = () => nav('settings', 'Chats');
  const newChat = async (account, balanced) => {
    await press(page ? 'mobile-new' : 'nav-add');
    await until(
      (s) =>
        s.page === 'Chats' &&
        !s.messages &&
        !s.draft &&
        s.balance.selected === account &&
        s.balance.settled &&
        s.balance.balanced === balanced,
      'Balance new chat',
    );
  };
  const checkPrefs = async (enabled, excluded = []) => {
    const matches = (p) =>
      !!p.balanceAccounts === enabled &&
      JSON.stringify(p.balanceExcludedConnections || []) === JSON.stringify(excluded);
    await until(
      (s) =>
        !s.balance.busy &&
        !s.saving &&
        matches({
          balanceAccounts: s.balance.enabled,
          balanceExcludedConnections: s.balance.excluded,
        }),
      'Save balancing choices',
    );
    // These are private preferences of this device. The viewer must never
    // overwrite the paired desktop's defaults, even while it syncs drafts.
    const local = await state();
    const prefs = saved().meta.preferences;
    if (page) {
      assert(!('balanceAccounts' in prefs));
      assert(!('balanceExcludedConnections' in prefs));
    } else {
      assert(matches(prefs));
      if (!enabled) assert(!('balanceAccounts' in prefs));
      if (!excluded.length) assert(!('balanceExcludedConnections' in prefs));
    }
    assert(!('balanceExcluded' in prefs));
    assert(!local.balance.failed);
  };
  const toggle = async (id, enabled, excluded = []) => {
    await reveal(id, id === master ? 0.26 : 0.6);
    await press(id);
    await checkPrefs(enabled, excluded);
  };
  const usage = async (kind, short, long, count) => {
    const key = kind + '-codex-';
    const expected = [short, long];
    await until(
      (s) => {
        const limits = Object.entries(s.balance.pools).find(([k]) => k.startsWith(key))?.[1];
        return (
          limits?.length === 2 &&
          limits.every((v, i) => v.count === count && v.used === expected[i])
        );
      },
      'Average both ' + kind + ' limits at ' + expected + ' over ' + count + ' accounts',
    );
  };
  await until((s) => s.ready && s.available === 4 && s.models > 0, 'Ready to balance');
  await checkPrefs(false);
  // A previous device may have left its protected scratch open. Leave it
  // intact and exercise a fresh choice, as a new user action would do.
  if (page && (await state()).draft) {
    await press('mobile-new');
    await until((s) => !s.messages && !s.draft, 'Open a fresh scratch on the second device');
  }
  await nav('connections', 'Connections');
  await usage('overall', 45, 27, 2);
  await reveal('chat-' + second, 0.49);
  await capture('overall');
  await nav('connections', 'Chats');
  await settings();
  await capture('off');
  await toggle(master, true);
  await usage('balance', 45, 27, 2);
  await until(
    (s) => s.balance.selected === second && s.balance.settled && s.balance.balanced,
    'Initial pick by usage',
  );
  assert.equal(saved().meta.preferences.connectionByProvider.codex, first);
  await reveal(master, 0.24);
  await capture('settings');
  await toggle('balance-' + second, true, [second]);
  await usage('balance', 82, 42, 1);
  await until((s) => s.balance.selected === first && !s.balance.balanced, 'Exclusion takes effect');
  await capture('excluded');
  await toggle('balance-' + first, true, [second, first]);
  assert.equal((await state()).balance.selected, first);
  await toggle('balance-' + first, true, [second]);
  await toggle(master, false, [second]);
  assert(!(await state()).controls['balance-' + first]);
  await toggle(master, true, [second]);
  await usage('balance', 82, 42, 1);
  if (page) {
    await page.reload();
    await until(
      (s) =>
        s.ready &&
        s.available === 4 &&
        s.models > 0 &&
        s.balance.enabled &&
        s.balance.excluded.includes(second),
      'Restore local balancing preferences on this verified workspace',
      30000,
    );
    await checkPrefs(true, [second]);
    if ((await state()).draft) {
      // The newest non-empty draft was written by the other test device.
      // Reload restores it with its original, now excluded account.
      const restored = await state();
      assert.equal(restored.draft, 'Hold this draft'.length);
      assert.equal(restored.balance.selected, second);
      assert(!restored.balance.following);
      await newChat(first, false);
    }
    await settings();
    await usage('balance', 82, 42, 1);
  }
  await toggle('balance-' + second, true);
  await usage('balance', 45, 27, 2);
  await chats();
  await until((s) => s.balance.selected === second && s.balance.settled, 'New candidate included');
  await capture('chosen');
  await press('location-2');
  await until((s) => s.balance.picking, 'Freeze while choosing');
  await press('agent-' + first);
  await until(
    (s) => !s.balance.picking && !s.balance.following && s.balance.selected === first,
    'Manual choice is pinned',
  );
  await newChat(second, true);
  // /new follows the pool again. Its automatic choice cannot overwrite
  // the explicit login the user chose in the picker.
  if (!page) await press('composer-text');
  await type('/new ');
  await until((s) => s.draft === 5 && s.composition.send, 'Ready to start a balanced /new');
  await press('submit');
  await until(
    (s) =>
      s.composition.scratch &&
      !s.draft &&
      !s.saving &&
      s.balance.following &&
      s.balance.selected === second &&
      s.balance.settled,
    'Balance /new without remembering the automatic account',
  );
  assert.equal(saved().meta.preferences.connectionByProvider.codex, first);
  if (!page) await press('composer-text');
  await type('Hold this draft');
  await settings();
  await toggle('balance-' + second, true, [second]);
  await usage('balance', 82, 42, 1);
  const current = await state();
  assert.equal(current.balance.selected, second);
  assert(current.draft);
  await chats();
  await newChat(first, false);
  await nav('connections', 'Connections');
  await usage('overall', 82, 42, 1);
  await reveal('chat-' + second);
  await press('chat-' + second);
  await until(
    (s) => s.page === 'Chats' && s.balance.selected === second && !s.balance.following,
    'Explicit Chat stays on excluded account',
  );
  await settings();
  await toggle('balance-' + second, true);
  await toggle(master, false);
  await chats();
  await press(page ? 'mobile-new' : 'nav-add');
  const remembered = await until(
    (s) => !s.draft && !s.balance.enabled && !s.saving && s.models > 0,
    'New conversation with balancing disabled',
  );
  assert.equal(remembered.balance.selected, second, 'Remember the explicitly named account');
  assert.equal(saved().meta.preferences.connectionByProvider.codex, page ? first : second);
  await press('location-2');
  await press('agent-' + first);
  await until(
    (s) => !s.balance.picking && !s.saving && s.balance.selected === first,
    'Restore the original fixture default',
  );
  assert.equal(saved().meta.preferences.connectionByProvider.codex, first);
  assert.equal(saved().chats.length, 0);
  console.log('balance-journey passed');
}
