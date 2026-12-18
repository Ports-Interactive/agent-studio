// Full v1 relay plus a native window and an authenticated GPUI viewer. Verify
// actual foreground leases and fragment activation without any OS subscription.
import assert from 'node:assert/strict';

export async function viewerAlerts({ desktop, page, button, until, screen, ready, name }) {
  const baseline = ready.alerts.pending;
  const before = new Set(desktop.saved().chats.map((c) => c.id));
  await desktop.press('nav-add');
  await desktop.until((s) => !s.messages && !s.saving, 'New chat for ' + name);
  await desktop.send('[question]');
  await desktop.until(
    (s) => s.questions === 1 && s.alerts.pending === baseline + 1 && !s.saving,
    'Desktop pending question',
  );
  const chat = desktop.saved().chats.find((c) => !before.has(c.id));
  assert(chat);
  const id = chat.id;
  const pending = baseline + 1;
  await desktop.press('nav-add');
  await desktop.until(
    (s) => !s.messages && s.alerts.pending === pending,
    'Leave the pending reply on the desktop',
  );
  await until(
    (s) => s.alerts.pending === pending && s.chats === ready.chats + 1,
    'Question visible on the viewer',
  );
  const view = page.waitForRequest(
    (req) =>
      req.url().endsWith('/v1/notification-view') &&
      req.method() === 'POST' &&
      req.postDataJSON()?.conversationId === id,
  );
  await page.evaluate((hash) => {
    location.hash = hash;
  }, '#conversation=' + id);
  await until(
    (s) => s.controls['answer-0'] && s.alerts.pending === pending && !s.alerts.unseen.includes(id),
    'Notification opens chat without acknowledging the question',
  );
  const request = await view;
  const lease = request.postDataJSON();
  assert(lease.revision > 0);
  assert.equal((await request.response()).ok(), true);
  assert.equal(new URL(page.url()).hash, '');
  await screen('opened-question');
  await button('answer-0');
  await button('submit-answers');
  await until(
    (s) => s.outcome === 'complete' && !s.saving && !s.alerts.unseen.includes(id),
    'Read completed reply on the viewer',
  );
  await desktop.until(
    (s) => s.alerts.pending === pending && s.alerts.unseen.includes(id) && !s.running && !s.saving,
    'Unseen completion on the other device',
  );
  await desktop.shot(name + '-unread');
  await desktop.press('open-' + id);
  await desktop.until(
    (s) => s.messages === 2 && !s.alerts.unseen.includes(id) && s.alerts.pending === pending,
    'Clear only the desktop dot',
  );
  const receipt = desktop.saved().chats.find((c) => c.id === id).messages[1].questions[0];
  assert.equal(receipt.status, 'answered');
  assert.deepEqual(receipt.response.answers, [{ id: 'paint', values: ['Blue'] }]);
  console.log(name, 'pending, fragment, foreground lease, reply and per-device unread passed');
}
