// The ordinary desktop QA constructs all of these paths itself. No installed
// profile, sign-in or provider login is used. Never log raw session data.
import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';

function checked(s) {
  const r = s.usage;
  return (
    s.ready &&
    s.provider === 'codex' &&
    r?.available &&
    !r.checking &&
    !r.error &&
    r.limits === 2 &&
    r.credits &&
    !r.kept &&
    r.cache
  );
}

// The fake app-server gate exists only below this disposable QA profile.
// Keep the first secondary reading pending until the picker is on screen.
export function delayMeter(profile) {
  assert(existsSync(join(profile, '.studio-qa')));
  const {
    rest: { fleet },
  } = JSON.parse(readFileSync(join(profile, 'workspace.json'), 'utf8'));
  const account = fleet.accounts.find(
    (a) => a.provider === 'codex' && a.name === 'Codex secondary',
  );
  const secondary = fleet.connections.find((c) => c.accountId === account.id);
  assert.match(secondary.id, /^[0-9a-f-]{36}$/);
  writeFileSync(join(profile, '.fixture-picker-account'), secondary.id, { flag: 'wx' });
}

async function pickerLimits({ connections, selected, codex, profile, input, until, shot, page }) {
  const alternate = connections.find((c) => codex.has(c.accountId) && c.id !== selected).id;
  const row = (id) => 'agent-' + id;
  const cell = (id, slot, state = 'used') => 'picker-' + id + '-' + slot + '-' + state;
  const weekly = (id, state) => cell(id, 'weekly', state);
  const five = (id, state) => cell(id, 'five-hour', state);
  let before;
  if (!page) {
    assert.equal(readFileSync(join(profile, '.fixture-picker-account'), 'utf8'), alternate);
    await until((s) => {
      const controls = s.controls;
      if (
        !s.composition.agentOpen ||
        !controls[five(selected)] ||
        !controls[weekly(selected)] ||
        !controls[five(alternate, 'checking')] ||
        !controls[weekly(alternate, 'checking')] ||
        !existsSync(join(profile, '.fixture-picker-waiting'))
      )
        return false;
      before = controls;
      return true;
    }, 'Current and pending quota bars');
    await shot('usage-pending');
    input('down');
    await until(
      (s) =>
        s.composition.agentOpen &&
        s.balance.selected === selected &&
        s.controls['agent-highlight-' + alternate] &&
        s.controls[weekly(alternate, 'checking')],
      'Highlight secondary while its first response waits',
    );
    writeFileSync(join(profile, '.fixture-picker-release'), '1', { flag: 'wx' });
  }
  let bars;
  await until((s) => {
    const controls = s.controls;
    if (
      !s.composition.agentOpen ||
      !s.balance.picking ||
      s.balance.selected !== selected ||
      !connections.every(
        (c) => controls[weekly(c.id)] && (c.id === alternate || controls[five(c.id)]),
      )
    )
      return false;
    bars = controls;
    return true;
  }, 'Account-scoped readings on every visible option');
  assert(
    !bars[five(alternate)] &&
      !bars[five(alternate, 'checking')] &&
      !bars[weekly(alternate, 'checking')],
    'Omitted first limit must disappear',
  );
  const aligned = (n, expected, message) =>
    assert(Math.abs(n - expected) < 1.1, message + ' ' + n + ' and ' + expected);
  const [firstX, firstY, firstW] = bars[five(selected)];
  const [weekX, weekY] = bars[weekly(selected)];
  aligned(firstY, weekY, 'Both limits on one line');
  assert(firstX + firstW <= weekX, 'No overlap in paired readings');
  for (const { id } of connections) {
    const [x, y, w, h] = bars[row(id)];
    const [bx, by, bw, bh] = bars[weekly(id)];
    assert(
      bx >= x && by >= y && bw > 0 && bh > 0 && bx + bw <= x + w + 1 && by + bh <= y + h + 1,
      'Limit within the choice',
    );
    if (page) {
      assert(by > y + h / 3, 'The phone stacks limits below each account');
    } else {
      assert(bx > x + w / 3, 'Wide options keep readings beside the account name');
      aligned(bx, weekX, 'Weekly columns aligned despite omitted window');
      if (id !== alternate) aligned(bars[five(id)][0], firstX, 'Five-hour columns aligned');
    }
  }
  if (before) {
    assert(
      bars['agent-highlight-' + alternate],
      'A late response cannot reset the keyboard highlight',
    );
    for (const key of [row(selected), row(alternate), weekly(selected)]) {
      aligned(before[key][0], bars[key][0], 'Stable origin during reply');
      aligned(before[key][2], bars[key][2], 'Stable width during reply');
    }
  }
  if (page) {
    const option = page.getByRole('option', { name: 'Codex · Codex secondary', exact: true });
    const active = page.getByRole('option', { name: 'Codex · Codex QA', exact: true });
    await option.waitFor();
    const weeklyText = await option.getAttribute('aria-description');
    assert(
      weeklyText.includes('Weekly 18% used') &&
        weeklyText.includes('Resets ') &&
        !weeklyText.includes('5-hour'),
      weeklyText,
    );
    const activeText = await active.getAttribute('aria-description');
    assert(
      /5-hour 4[23]% used/.test(activeText) && activeText.includes('Weekly 24% used'),
      activeText,
    );
    assert.equal(await active.getAttribute('aria-selected'), 'true');
    assert.equal(await option.getAttribute('aria-selected'), 'false');
  }
  return alternate;
}

async function details({ until, press, shot, saved, profile, input, page }) {
  let selected;
  let scratch;
  await until((s) => {
    if (!checked(s) || !s.balance.selected) return false;
    selected = s.balance.selected;
    scratch = s.composition.scratch;
    return true;
  }, 'Fresh Codex account reading and two limit windows');
  const { accounts, connections } = saved().meta.fleet;
  const codex = new Set(accounts.filter((a) => a.provider === 'codex').map((a) => a.id));
  const expected = connections.filter((c) => scratch || codex.has(c.accountId));
  assert.equal(expected.length, scratch ? 4 : 2);
  assert(expected.some((c) => c.id === selected && codex.has(c.accountId)));
  await press('usage-strip');
  await until((s) => checked(s) && s.panel && s.controls['refresh-usage'], 'Usage details');
  await shot('usage-details');
  await press('refresh-usage');
  await until((s) => checked(s) && s.panel, 'Refresh usage');
  await press('close-panel');
  await until((s) => !s.panel, 'Back to the chat');
  await press('location-2');
  // A fresh conversation offers every provider. In a saved one only the
  // current provider's other accounts can be chosen for the next reply.
  await until(
    (s) =>
      s.composition.agentOpen &&
      s.balance.picking &&
      s.balance.selected === selected &&
      expected.every((c) => s.controls['agent-' + c.id]) &&
      connections.every((c) => expected.includes(c) || !s.controls['agent-' + c.id]),
    'Account picker with the active login and eligible alternatives',
  );
  const alternate = process.argv.includes('--delayed-meter')
    ? await pickerLimits({ connections, selected, codex, profile, input, until, shot, page })
    : null;
  // Keep the desktop pointer still beyond the 500 ms tooltip delay. The
  // account menu and its limit bars should remain unobstructed.
  if (scratch) await pause(700);
  await shot('usage-accounts');
  if (alternate && !page) {
    // The keyboard arrow selected a different row before the reading.
    // Confirmation must still use that row, without another pointer click.
    input('enter');
    await until(
      (s) =>
        !s.composition.agentOpen &&
        s.balance.selected === alternate &&
        !s.saving &&
        !s.usage.checking &&
        s.usage.limits === 1,
      'Keyboard selection preserved across late reading',
    );
    await shot('usage-weekly-only');
    await press('location-2');
    await press('agent-' + selected);
  } else await press('location-2');
  await until(
    (s) =>
      !s.composition.agentOpen &&
      !s.balance.picking &&
      s.balance.selected === selected &&
      !s.controls['agent-' + selected] &&
      checked(s),
    'Close account picker without changing the reading',
  );
  if (alternate && !page) {
    // This per-connection login marker is implemented by the QA process
    // only. Keep all of its existing data while reporting a lapsed login.
    const marker = join(profile, '.workflow-login-required');
    writeFileSync(marker, alternate, { flag: 'wx' });
    await press('location-2');
    await until(
      (s) =>
        s.available === 3 &&
        s.composition.agentOpen &&
        s.controls['agent-' + alternate] &&
        !Object.keys(s.controls).some((key) => key.startsWith('picker-' + alternate + '-')) &&
        s.controls['picker-' + selected + '-weekly-used'],
      'Sign-in needed hides only the affected limit bars',
    );
    await shot('usage-login-needed');
    await press('location-2');
    await until((s) => !s.composition.agentOpen, 'Close the signed-out picker');
    writeFileSync(marker, randomUUID(), { flag: 'w' });
    await press('location-2');
    await until(
      (s) =>
        s.available === 4 &&
        s.composition.agentOpen &&
        s.controls['picker-' + alternate + '-weekly-used'],
      'The weekly bar returns after sign-in',
    );
    await press('location-2');
    await until(
      (s) => !s.composition.agentOpen && s.balance.selected === selected && checked(s),
      'A change to an unrelated login preserves selection',
    );
  }
}
export async function nativeUsage({ profile, press, until, send, shot, saved, input }) {
  assert(existsSync(join(profile, '.studio-qa')));
  await details({ press, until, shot, saved, profile, input });
  await send('[usage-live]');
  await until(
    (s) => s.usage?.live && checked(s) && !s.running && s.outcome === 'complete' && !s.saving,
    'Deliver a live Codex reading',
  );
  await shot('usage-live');
  const path = join(
    profile,
    'prefs-' +
      createHash('sha256').update('local\0agent-studio.usage-readings').digest('hex') +
      '.json',
  );
  const cache = JSON.parse(JSON.parse(readFileSync(path, 'utf8')));
  const readings = Object.values(cache.readings);
  const connection = saved().chats[0].settings.connectionId;
  assert.equal(cache.version, 1);
  assert(
    readings.some(
      (r) =>
        r.provider === 'codex' &&
        r.connectionId === connection &&
        r.windows.length === 2 &&
        r.credits?.balance === 31.75,
    ),
  );
  assert(readings.every((r) => !r.live && !r.kept && !r.partial && !r.authMode));
  assert(!JSON.stringify(saved()).includes('usage-readings'));
  console.log('Fresh account usage, session event and separate device cache passed');
}

export async function viewerUsage({ page, until, button, screen, desktop, type }) {
  await details({ until, press: button, shot: screen, saved: desktop.saved, page });
  const active = await until(
    (s) => checked(s) && s.usage.live,
    'Receive live account state from the owning computer',
  );
  // An empty, never-used Viewer does not grant the next launch an implicit
  // execution environment. Retain this exact account through an unsent draft.
  const draft = 'Keep this account';
  assert(active.composition.scratch && !active.draft);
  await type(draft);
  await desktop.until(
    (s) => s.composition.scratches === 1 && !s.saving,
    'Save the assigned Viewer draft before reloading',
  );
  await page.reload();
  await until(
    (s) =>
      s.draft === draft.length &&
      s.composition.placed &&
      s.balance.selected === active.balance.selected &&
      checked(s) &&
      s.usage.live,
    'Restore private viewer, refresh retained readings and apply presence',
  );
  await screen('usage-restored');
  await button('composer-text');
  await page.keyboard.press('Control+a');
  await page.keyboard.press('Backspace');
  await until((s) => !s.draft && !s.saving && checked(s), 'Clear the synthetic draft');
  await desktop.until(
    (s) => s.composition.scratches === 0 && !s.saving,
    'Exchange the clear before pairing the next engine',
  );
  console.log('Verified viewer received live account state, refreshed and reopened');
}
