// Both clients use the ordinary host service, with only the executable
// swapped by the isolated test profile. Never run against a staged or
// installed profile. Synthetic request ids remain in the disposable fixture.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { scroller } from './scroll.mjs';

export async function accountCredits(driver) {
  const { name, profile, press, until, state, shot, page, saved } = driver;
  assert(['desktop', 'chromium', 'webkit'].includes(name));
  assert(existsSync(join(profile, '.studio-qa')));
  const marker = join(profile, '.fixture-credits');
  const consumed = marker + '.redeemed',
    confirmed = marker + '.confirmed';
  const active = await until(
    (s) => s.ready && s.provider === 'codex' && s.balance?.selected && s.controls['usage-strip'],
    'Codex scratch',
  );
  const id = active.balance.selected;
  const fleet = saved().meta.fleet;
  assert(
    fleet.connections.some(
      (c) =>
        c.id === id && fleet.accounts.some((a) => a.id === c.accountId && a.provider === 'codex'),
    ),
  );
  assert(!existsSync(consumed) && !existsSync(confirmed));
  if (!existsSync(marker + '.anchor'))
    writeFileSync(marker + '.anchor', String(Math.floor(Date.now() / 1000)), { flag: 'wx' });
  writeFileSync(marker, id, { flag: 'wx' });

  // Open the selected native conversation on each paired client. Browser
  // isolation runs without a prior native turn still exercise the controls.
  const prior = saved().chats.find((c) => c.title === '[credit-account]');
  if (page && prior) {
    assert.equal(prior.settings.connectionId, id);
    if (!active.messages) {
      await press('open-nav');
      await until((s) => s.controls['open-' + prior.id], 'Paired quota conversation');
      await press('open-' + prior.id);
    }
    await until(
      (s) => !s.drawer && s.balance.selected === id && s.messages === 2,
      'Selected account and conversation',
    );
  }
  if (page && !prior) assert(process.argv.includes('--web-only'));

  if (!page) {
    assert(!active.draft);
    await driver.send('[credit-account]');
    await until((s) => s.running && s.usage.live, 'Synthetic Codex live limit before login change');
    await press('composer-text');
    await driver.type('untouched draft');
  }
  const draft = (await state()).draft;
  const offer = 'reset-' + id;
  const mounted = (s) => s.usage.controls.notices === 1 && s.controls[offer];
  const visible = async (key, box = 'panel-scroll') => {
    const wheel = scroller(driver, box);
    const end = Date.now() + 18000;
    for (;;) {
      const current = await until((s) => s.controls[key] && s.controls[box], 'Locate ' + key);
      const [, y, , h] = current.controls[key],
        [, top, , height] = current.controls[box];
      // GPUI reports separately rounded f32 logical edges at high DPI.
      // Check the edges actually drawn by the renderer.
      const pixel = (edge) => Math.round(edge * current.scale);
      if (pixel(y) >= pixel(top) && pixel(y + h) <= pixel(top + height)) {
        await pause(130);
        const settled = (await state()).controls[key];
        if (settled && Math.abs(settled[1] - y) <= 0.5) return;
      } else await wheel(y + h / 2 - top - height / 2);
      assert(Date.now() < end, 'Reveal ' + key);
    }
  };
  await press('usage-strip');
  await visible('refresh-usage');
  await press('refresh-usage');
  await until(
    (s) => s.usage.controls.eligible && !s.usage.checking && mounted(s),
    'Reset offer and a single unarchived notice',
  );
  await visible(offer);
  await shot('offer');
  await press(offer);
  await until(
    (s) => s.controls['confirm-reset'] && s.controls['cancel-reset'],
    'Explicit credit confirmation',
  );
  await shot('confirmation');
  await press('cancel-reset');
  await until(
    (s) => s.controls['refresh-usage'] && mounted(s) && !s.controls['confirm-reset'],
    'Cancel back to Usage',
  );
  assert(!existsSync(consumed));
  if (!page) {
    await visible(offer);
    await press(offer);
    await until((s) => s.controls['confirm-reset'], 'Reopen before changing account');
    writeFileSync(marker + '.change', '1', { flag: 'wx' });
    await until(
      (s) =>
        !s.running &&
        !s.saving &&
        s.available === 4 &&
        s.controls['refresh-usage'] &&
        !s.controls['confirm-reset'] &&
        mounted(s),
      'An account change retires the old confirmation and rechecks the selected connection',
    );
    assert(!existsSync(consumed));
    await visible(offer);
    await shot('login-changed');
  }
  if (!page || prior) {
    const checked = await until(
      (s) => !s.usage.checking && s.usage.chatSpend && s.usage.spendLimits === 2,
      'Fresh reply and attribution to both measured periods',
    );
    assert.deepEqual(checked.usage.chatSpend, {
      input: 1500,
      output: 125,
      cost: 0.125006,
      credits: 3.12515,
      partial: false,
    });
    const recorded = saved()
      .chats.find((c) => c.title === '[credit-account]')
      .messages.at(-1);
    const { before, after } = recorded.accountUsage;
    assert.deepEqual(
      before.windows.map((w) => w.usedPercent),
      [91, 19],
    );
    assert.deepEqual(
      after.windows.map((w) => w.usedPercent),
      [95, 24],
    );
    assert.deepEqual(
      before.windows.map((w) => w.resetsAt),
      after.windows.map((w) => w.resetsAt),
    );
    await visible('chat-spend');
    await shot('quota-share');
    if (page) {
      const group = page.getByRole('group', { name: 'Chat usage and spend' }).first();
      await group.waitFor();
      const text = await group.textContent();
      for (const item of [
        '5-hour limit used',
        'Weekly limit used',
        '4%',
        '5%',
        '$0.125006',
        '3.12515',
      ])
        assert(text.includes(item), item + ' in ' + text);
    }
    const wheel = scroller(driver, 'panel-scroll');
    await wheel(-280);
    await shot('quota-pace');
    console.log(name, 'Five-hour and weekly usage attribution with a live reset period passed');
  }
  await press('close-panel');
  await until((s) => !s.panel && !s.usage.controls.notices, 'Close and clear notices');
  if (page) await press('open-nav');
  await press('connections');
  await until((s) => s.page === 'Connections' && mounted(s), 'Owner notices on Connections');
  await visible(offer, 'connections-scroll');
  await shot('connections-credit');
  await press(offer);
  await until(
    (s) => s.controls['confirm-reset'] && s.controls['cancel-reset'],
    'Confirm target on Connections',
  );
  await press('confirm-reset');
  await until(
    (s) => !s.panel && s.usage.controls.retry && mounted(s),
    'Dropped response offers one retry',
  );
  const first = JSON.parse(readFileSync(consumed, 'utf8'));
  assert.equal(first.connection, id);
  assert(!existsSync(confirmed));
  await visible(offer, 'connections-scroll');
  await shot('unconfirmed');
  await visible('exit-connections', 'connections-scroll');
  await press('exit-connections');
  await until(
    (s) => s.page === 'Chats' && !s.usage.controls.notices && s.usage.controls.retry,
    'Preserve the attempt only',
  );
  await press('usage-strip');
  await until(
    (s) => s.controls['refresh-usage'] && mounted(s) && s.usage.controls.retry,
    'Continue the same attempt from Usage',
  );
  await visible(offer);
  await press(offer);
  await until((s) => s.controls['confirm-reset'] && s.usage.controls.retry, 'Confirm retry');
  await shot('confirm-retry');
  await press('confirm-reset');
  await until(
    (s) =>
      s.controls['refresh-usage'] &&
      s.usage.controls.result &&
      !s.usage.controls.pending &&
      !s.usage.controls.eligible &&
      !s.usage.controls.retry &&
      !s.usage.checking &&
      !s.usage.error &&
      !s.controls[offer],
    'Already redeemed, refresh to 20% and retire old reset',
  );
  assert.deepEqual(JSON.parse(readFileSync(confirmed, 'utf8')), first);
  await visible('refresh-usage');
  await shot('redeemed');
  await press('close-panel');
  await until(
    (s) => !s.panel && s.draft === draft && !s.usage.controls.notices,
    'Keep original draft',
  );
  assert(!JSON.stringify(saved()).includes(first.key));
  for (const source of [marker, consumed, confirmed]) renameSync(source, source + '.' + name);
  console.log(
    name,
    'Workspace notices, reset cancellation, lost-reply retry and refreshed limits passed',
  );
}
