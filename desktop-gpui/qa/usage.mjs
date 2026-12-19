// The ordinary desktop QA constructs all of these paths itself. No installed
// profile, sign-in or provider login is used. Never log raw session data.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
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

async function details({ until, press, shot, saved }) {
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
  // Keep the desktop pointer still beyond the 500 ms tooltip delay. The
  // account menu and its limit bars should remain unobstructed.
  if (scratch) await pause(700);
  await shot('usage-accounts');
  await press('location-2');
  await until(
    (s) =>
      !s.composition.agentOpen &&
      !s.balance.picking &&
      s.balance.selected === selected &&
      !s.controls['agent-' + selected] &&
      checked(s),
    'Close account picker without changing the reading',
  );
}
export async function nativeUsage({ profile, press, until, send, shot, saved }) {
  assert(existsSync(join(profile, '.studio-qa')));
  await details({ press, until, shot, saved });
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
  await details({ until, press: button, shot: screen, saved: desktop.saved });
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
