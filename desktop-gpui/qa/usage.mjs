// The ordinary desktop QA constructs all of these paths itself. No installed
// profile, sign-in or provider login is used. Never log raw session data.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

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

async function details({ until, press, shot }) {
  await until(checked, 'Fresh Codex account reading and two limit windows');
  await press('usage-strip');
  await until((s) => checked(s) && s.panel && s.controls['refresh-usage'], 'Usage details');
  await shot('usage-details');
  await press('refresh-usage');
  await until((s) => checked(s) && s.panel, 'Refresh usage');
  await press('close-panel');
  await until((s) => !s.panel, 'Back to the chat');
  await press('location-2');
  await until((s) => s.panel && s.controls['manage-agent'], 'Account picker');
  await shot('usage-accounts');
  await press('close-panel');
  await until((s) => !s.panel, 'Close account picker');
}
export async function nativeUsage({ profile, press, until, send, shot, saved }) {
  assert(existsSync(join(profile, '.studio-qa')));
  await details({ press, until, shot });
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

export async function viewerUsage({ page, until, button, screen }) {
  await details({ until, press: button, shot: screen });
  await until(
    (s) => checked(s) && s.usage.live,
    'Receive live account state from the owning computer',
  );
  await page.reload();
  await until(
    (s) => checked(s) && s.usage.live,
    'Restore private viewer, refresh retained readings and apply presence',
  );
  await screen('usage-restored');
  console.log('Verified viewer received live account state, refreshed and reopened');
}
