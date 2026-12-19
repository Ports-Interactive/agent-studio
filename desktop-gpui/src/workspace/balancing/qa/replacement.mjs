// A real local emitter and a second, deliberately delayed account. The
// opt-in driver must never target an existing profile or redeem a credit.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export async function replaceLogin({ profile, press, shot, until, saved, page }, id, marker) {
  assert(!page && process.argv.includes('--native-only'));
  assert(existsSync(join(profile, '.studio-qa')));
  assert.equal(marker, join(profile, '.fixture-credits'));
  assert.equal(readFileSync(marker, 'utf8'), id);
  const signal = join(profile, '.fixture-picker-release');
  const waiting = join(profile, '.fixture-picker-waiting');
  const other = readFileSync(join(profile, '.fixture-picker-account'), 'utf8');
  assert.notEqual(id, other);
  const average = (s) =>
    Object.entries(s.balance.pools).find(([key]) => key.startsWith('overall-codex-'))?.[1] ?? [];
  const used = (s) => average(s).map((p) => p.used);
  const complete = (s) =>
    s.page === 'Connections' &&
    !s.panel &&
    !s.saving &&
    s.available === 4 &&
    s.balance.selected === id &&
    s.usage.live &&
    s.usage.controls.eligible &&
    !s.usage.checking &&
    s.controls['reset-' + id];
  try {
    await press('close-panel');
    await until((s) => !s.panel && !s.usage.controls.notices, 'Close the usage panel');
    await shot('balance-live-meter');
    await press('connections');
    const start = await until(
      (s) => complete(s) && existsSync(waiting) && average(s).length === 2,
      'Wait for an open round with a valid prior login',
    );
    assert.deepEqual(used(start), [91, 19]);
    assert(average(start).every((p) => p.count === 1));
    await shot('balance-before-replacement');
    writeFileSync(marker + '.change', '1', { flag: 'wx' });
    const changed = await until(
      (s) => complete(s) && !s.running && s.outcome === 'complete' && s.usage.cache,
      'Apply the new login while another account is still waiting',
    );
    assert(!existsSync(signal));
    assert.equal(saved().chats[0].settings.connectionId, id);
    await shot('balance-after-replacement');
    assert(
      !used(changed).some((v) => v === 91 || v === 19),
      'A revoked login remained in the overall average',
    );
  } finally {
    if (!existsSync(signal)) writeFileSync(signal, '', { flag: 'wx' });
  }
  const fresh = await until(
    (s) => complete(s) && used(s)[0] === 95 && used(s)[1] === 21,
    'Publish the replacement and the secondary weekly window after the round settles',
  );
  assert.deepEqual(
    average(fresh).map((w) => w.count),
    [1, 2],
  );
  assert(!existsSync(marker + '.redeemed') && !existsSync(marker + '.confirmed'));
  await shot('balance-final-replacement');
  console.log('Only the affected aggregate retired on login replacement during an open round');
}
