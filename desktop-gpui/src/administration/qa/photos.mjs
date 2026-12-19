// Exercise the product against a fresh 1.x loopback server. Only the fixture
// cache is manufactured. Both clients, every edit and the images API are real.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { oldViewer } from '../../../relay-client/tests/handoff.mjs';
import { photo, photoMessage } from '../../../relay-client/tests/photos.mjs';
import { transferPrompt } from './transfer.mjs';

export async function legacyImages({ relay, name, page, desktop, press, shot, until, state }) {
  const find = () =>
    desktop
      .saved()
      .chats.find((c) => c.messages[0].blocks.some((b) => b.text === transferPrompt(name)));
  const chat = find();
  assert(chat && chat.messages.length === 2);
  const selected = photo(name === 'chromium' ? 'icon-192.png' : 'apple-touch-icon.png');
  const duplicate = { ...selected.inline, id: randomUUID(), name: 'Other name.png' };
  const uploads = () => relay.counts.get('PUT /v1/images/' + selected.hash) ?? 0;
  const reads = () => relay.counts.get('GET /v1/images/' + selected.hash) ?? 0;
  const runs = relay.observeRuns();
  const old = await oldViewer(
    page,
    relay,
    chat.id,
    'Reviewed photos ' + name,
    false,
    (_base, local) => {
      local.messages.push(photoMessage([selected.inline, duplicate]));
    },
  );
  const verify = ({ title, messages }) => {
    assert.equal(title, old.label);
    assert.equal(messages.length, 3);
    assert.deepEqual(messages[2].images, [
      selected.reference,
      { ...selected.reference, id: duplicate.id, name: duplicate.name },
    ]);
  };
  const restore = async () => {
    await page.reload();
    await until(
      (s) => s.ready && s.chats === 2 && s.available === 4 && !s.saving,
      'Restore both test chats',
      45000,
    );
  };
  await old.seed();
  await restore();
  assert.equal(uploads(), 0);
  await press('open-nav');
  await press('connections');
  await press('relay-configure');
  await press('transfer-review');
  await until(
    (s) => s.sync.handoff.review && s.sync.handoff.ready === 3 && !s.sync.handoff.busy,
    'Review photo changes',
  );
  assert.equal(uploads(), 0);
  assert.equal((await old.read()).messages.length, 2);
  await press('transfer-apply');
  await until(
    (s) => s.sync.handoff.imported && !s.saving && !s.sync.handoff.error,
    'Apply the reviewed chat',
  );
  await desktop.until(
    (s) => !s.saving && !s.running && find()?.messages.length === 3,
    'Save the transferred photos in Windows',
    30000,
  );
  verify(find());
  verify(await old.read());
  assert.equal(uploads(), 1);
  await old.unchanged();
  await press('close-panel');
  await press('exit-connections');
  const thumb = 'image-' + selected.inline.id;
  await desktop.press('open-' + chat.id);
  await desktop.until(
    (s) => s.messages === 3 && s.pictures === 1 && s.controls[thumb],
    'Display the two identical photos on Windows',
    30000,
  );
  await desktop.press(thumb);
  await desktop.until((s) => s.preview, 'Show the native preview');
  await desktop.shot(name + '-photo-preview');
  await desktop.press('close-picture');
  await desktop.until((s) => !s.preview, 'Close the native preview');
  const reopen = async () => {
    await restore();
    if ((await state()).messages !== 3 || !(await state()).controls?.[thumb]) {
      await press('open-nav');
      await press('open-' + chat.id);
    }
    await until(
      (s) => !s.drawer && s.messages === 3 && s.controls[thumb],
      'Reveal the two stored images',
    );
  };
  const size = page.viewportSize();
  const narrow = 320;
  const checkRetry = async () => {
    const [x, , width] = (await state()).controls['retry-image'];
    const available = await page.evaluate(() => window.innerWidth);
    assert.equal(available, narrow, 'Use a narrow phone layout');
    assert(
      x >= 26 && x + width <= available - 26,
      'Keep the entire retry button inside the preview padding',
    );
  };
  try {
    await page.setViewportSize({ width: narrow, height: size.height });
    const before = reads();
    relay.fault = 'corrupt-picture';
    await reopen();
    await press(thumb);
    await until(
      (s) => s.preview && s.controls['retry-image'] && s.pictures === 0 && reads() > before,
      'Reject a valid PNG with the wrong checksum',
    );
    await shot('photo-checksum');
    await checkRetry();
    const refused = reads();
    relay.fault = 'missing-image';
    await press('retry-image');
    await until(
      (s) => s.preview && s.controls['retry-image'] && s.pictures === 0 && reads() > refused,
      'Retain Retry after an HTTP 404',
    );
    await shot('photo-missing');
    assert((await state()).controls['retry-image'], 'A missing photo must stay retryable');
    await checkRetry();
    const failed = reads();
    relay.fault = '';
    await press('retry-image');
    await until(
      (s) => s.preview && !s.controls['retry-image'] && s.pictures === 1 && reads() > failed,
      'Display the valid retry',
    );
    await shot('photo-recovered');
    await press('close-picture');
    await until((s) => !s.preview, 'Close the verified preview');
  } finally {
    relay.fault = '';
    await page.setViewportSize(size);
  }
  await reopen();
  await until(
    (s) => s.pictures === 1 && s.draft === old.draft.length && !s.running && !s.saving,
    'Restore the photos and draft after reload',
  );
  assert.equal(uploads(), 1);
  verify(await old.read());
  await old.unchanged();
  assert.deepEqual(runs, []);
  console.log(
    name,
    'passed legacy image transfer, hash deduplication, checksum and HTTP retry, native and web previews',
  );
}
