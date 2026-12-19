import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';

// Run only via the disposable GPUI product journey. No visual or diagnostic
// capture while a one-time key is on screen. Never use the system clipboard.
export async function administration({
  relay,
  press,
  until,
  state,
  shot,
  raw,
  input,
  page,
  engine,
}) {
  assert.equal(new URL(relay.origin).hostname, '127.0.0.1');
  const { call } = testDevice(relay);
  const path = 'v1/workspace-admin';
  const list = async () => (await call(path)).workspaces;
  const baseline = await list();
  const id = engine || 'desktop';
  const name = 'Prototype ' + id;
  const memberName = 'Support ' + id;
  const member = await call(path + '/workspaces', { name: memberName, role: 'member' });
  const count = baseline.length + 1;
  const check = (predicate, what) =>
    until((s) => s.administration && predicate(s.administration, s), what);
  const dialog = (which) =>
    check(
      (a, s) => a.dialog === which && !a.busy && (which === 'Closed' ? !s.panel : s.panel),
      'Open ' + which,
    );
  const screen = async (stage) => {
    const frame = await state();
    assert.notEqual(frame.administration.dialog, 'Key');
    assert(!frame.controls['workspace-key']);
    await pause(300);
    await shot((page ? '' : 'desktop-') + 'admin-' + stage);
  };
  const reveal = async (key) => {
    const get = () => until((s) => s.controls[key], 'Find ' + key);
    let frame = await get();
    for (let i = 0; i < 20; i++) {
      const [, y, , h] = frame.controls[key];
      const dy = y + h / 2 - frame.height * 0.43;
      if (Math.abs(dy) < 70) return;
      const amount = Math.sign(dy) * Math.min(Math.abs(dy), frame.height * 0.48);
      if (page) {
        const x = Math.round(frame.width * 0.48);
        const start = Math.round(frame.height * 0.5 + amount / 2);
        await page.evaluate(
          async ({ x, y, delta }) => {
            const el = document.elementFromPoint(x, y);
            const drag = (type, t) =>
              el.dispatchEvent(
                new PointerEvent(type, {
                  bubbles: true,
                  cancelable: true,
                  pointerId: 95,
                  pointerType: 'touch',
                  isPrimary: true,
                  clientX: x,
                  clientY: y - delta * t,
                  buttons: type === 'pointerup' ? 0 : 1,
                }),
              );
            drag('pointerdown', 0);
            for (let step = 1; step <= 12; step++) {
              await new Promise(requestAnimationFrame);
              drag('pointermove', 1 - (1 - step / 12) ** 2);
            }
            await new Promise((r) => setTimeout(r, 150));
            drag('pointerup', 1);
          },
          { x, y: start, delta: amount },
        );
      } else
        input(
          'wheel',
          frame.width * 0.58,
          frame.height * 0.53,
          -Math.sign(amount) * 120 * Math.max(1, Math.round(Math.abs(amount) / 63)),
        );
      await pause(300);
      frame = await get();
      if (Math.abs(frame.controls[key][1] - y) < 1) break;
    }
    const [, y, , height] = frame.controls[key];
    assert(y > 40 && y + height < frame.height, 'Reach ' + key + ' at ' + y);
  };
  const open = async (key) => {
    await reveal(key);
    await press(key);
  };
  const navigate = async (target) => {
    if (page) {
      await press('open-nav');
      await until((s) => s.drawer && s.controls.settings, 'Open navigation');
    }
    await press('settings');
    await until((s) => !s.drawer && s.page === target, 'Visit ' + target);
  };
  const manage = async (id) => {
    await open('workspace-' + id);
    await dialog('Manage');
  };
  const create = async (text) => {
    await open('workspace-create');
    await dialog('Create');
    await press('workspace-name');
    await raw(text);
    await check((a) => a.editable, 'Valid name');
    await pause(180);
    await press('workspace-save');
  };
  const cancel = async () => {
    await press('workspace-cancel');
    await dialog('Closed');
  };
  const issued = async (n) => {
    await check(
      (a, s) =>
        a.dialog === 'Key' &&
        !a.busy &&
        !a.refreshing &&
        s.controls['workspace-key'] &&
        a.count === n,
      'Issued a key',
    );
    if (page) {
      await page.evaluate(() => {
        window.studioHost.copy_theme = () => Promise.reject(new Error('Denied by fixture'));
      });
      await press('workspace-copy');
      await check((a) => a.error && !a.copied, 'A denied copy leaves the manual field visible');
      await page.evaluate(() => {
        window.studioHost.copy_theme = (value) =>
          value.length >= 32 ? Promise.resolve() : Promise.reject(new Error('Empty'));
      });
      await press('workspace-copy');
      await check((a) => a.copied && !a.error, 'One-time copy accepted by isolated clipboard');
    }
    await press('workspace-done');
    await dialog('Closed');
    assert(!(await state()).controls['workspace-key']);
  };

  await navigate('Settings');
  await check(
    (a) => a.count === count && a.verified && !a.refreshing,
    'Verified administration access',
  );
  await reveal('workspace-owner');
  await screen('settings');
  await manage('owner');
  await check((a) => a.protected && !a.roleEnabled, 'Protect server owner');
  await press('workspace-rotate');
  await press('workspace-disable');
  await dialog('Manage');
  await screen('owner');
  await cancel();

  await create(memberName);
  await check((a) => a.dialog === 'Create' && a.error && !a.busy, 'Reject duplicate names');
  assert.equal((await list()).length, count);
  await screen('duplicate');
  await cancel();
  await create(name);
  await issued(count + 1);
  let rows = await list();
  const created = rows.find((v) => v.name === name);
  assert(created?.enabled && created.role === 'member');
  await manage(created.id);
  await press('workspace-disable');
  await dialog('Disable');
  await screen('disable');
  await press('workspace-cancel');
  await dialog('Manage');
  assert((await list()).find((v) => v.id === created.id).enabled);
  await press('workspace-disable');
  await dialog('Disable');
  await press('workspace-save');
  await dialog('Closed');
  assert(!(await list()).find((v) => v.id === created.id).enabled);
  await manage(created.id);
  await check((a) => !a.roleEnabled && a.disabled > 0, 'Disabled member cannot be promoted');
  await press('workspace-rotate');
  await dialog('Rotate');
  await screen('rotate');
  await press('workspace-save');
  await issued(count + 1);
  assert((await list()).find((v) => v.id === created.id).enabled);

  relay.fault = 'administration-unavailable';
  try {
    await open('workspace-refresh');
    await check(
      (a) => a.unavailable && !a.verified && !a.refreshing,
      'Server outage suspends changes',
    );
    await open('workspace-create');
    await dialog('Closed');
    await screen('warning');
    // Keep the outage active during the multi-swipe trip back to the warning.
    // A scheduled access check can otherwise remove the retry control in flight.
    await reveal('workspace-check');
    await check((a) => a.unavailable && !a.refreshing, 'Retry is enabled');
    const before = relay.counts.get('GET /' + path) || 0;
    await press('workspace-check');
    await check(
      (a) =>
        a.unavailable &&
        !a.verified &&
        !a.refreshing &&
        (relay.counts.get('GET /' + path) || 0) > before,
      'Manual retry still reports the outage',
    );
  } finally {
    relay.fault = '';
  }
  await press('workspace-check');
  await check((a) => !a.unavailable && a.verified && !a.refreshing, 'Manual access recovery');
  await manage(member.workspace.id);
  await press('workspace-role');
  await until((s) => s.controls['workspace-role-admin'], 'Show role picker');
  await screen('role');
  await press('workspace-role-admin');
  await check((a) => a.admin && !a.busy, 'Selected administrator');
  await press('workspace-save');
  await dialog('Transfer');
  await screen('transfer');
  await press('workspace-save');
  await check(
    (a, s) => !a.verified && !a.count && a.notice && !s.panel,
    'Transferred role drops controls',
  );
  const other = testDevice(relay, undefined, member.token);
  assert.equal((await other.call(path)).role, 'admin');
  await other.call(
    path + '/workspaces/owner',
    { name: baseline.find((v) => v.id === 'owner').name, role: 'admin' },
    'PUT',
  );
  assert.equal((await call(path)).role, 'admin');
  await navigate('Chats');
  relay.fault = 'no-administration';
  try {
    const before = relay.counts.get('GET /' + path) || 0;
    await navigate('Settings');
    await check(
      (a, s) =>
        !a.refreshing &&
        !a.count &&
        !a.unavailable &&
        !s.controls['workspace-create'] &&
        (relay.counts.get('GET /' + path) || 0) > before,
      'Older relay offers no administration',
    );
    await navigate('Chats');
  } finally {
    relay.fault = '';
  }
  await navigate('Settings');
  await check((a) => a.verified && a.count === count + 1, 'Refresh after returning to Settings');
  await navigate('Chats');
  console.log(
    id,
    'passed workspace administration, stale relay, write interlocks, role transfer and recovery',
  );
}
