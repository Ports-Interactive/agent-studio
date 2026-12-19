// Real GPUI input in both windows. The relay and its remote job protocol run
// unchanged. Only the external Codex process and workspace data are fixtures.
import assert from 'node:assert/strict';

export async function queuedMessages({ desktop, page, name, type, button, until, state, screen }) {
  const first = '[hold] from ' + name;
  const next = 'First from ' + name;
  const following = 'Second from ' + name;
  const saved = () => desktop.saved().chats.find((c) => c.messages[0]?.blocks?.[0]?.text === first);
  const send = async (text) => {
    await type(text);
    await until((s) => s.composition.send, 'Enable sending a message');
    await button('submit');
    await until((s) => !s.draft, 'Consume the submitted draft');
  };
  const queue = async (text, count) => {
    await send(text);
    await until(
      (s) => s.queue === count && !s.saving && s.outcome === 'running',
      'Save queued message',
    );
    await desktop.until(
      (s) => s.queue === count && !s.saving && !s.draft,
      'Host receives queued message and draft removal',
    );
  };
  await send(first);
  await until(
    (s) => s.messages === 2 && s.outcome === 'running' && !s.saving,
    'Start a remote turn',
  );
  await desktop.until(
    (s) => !s.saving && s.running === 1 && !!saved(),
    'Host followed the viewer turn',
  );
  const id = saved().id;
  await desktop.press('open-' + id);
  await desktop.until(
    (s) => s.messages === 2 && s.outcome === 'running' && !s.saving,
    'Open on desktop',
  );
  await queue(next, 1);
  await queue(following, 2);
  const messages = () => desktop.saved().meta.queuedMessages.filter((q) => q.conversationId === id);
  assert.deepEqual(
    messages().map((q) => q.text),
    [next, following],
  );
  await screen('queue-sent');
  await desktop.shot(name + '-queue-received');

  // Unmount the PWA before ending the current reply. Nothing on the phone
  // can initiate the next two messages now.
  const url = page.url();
  await page.goto('about:blank');
  await desktop.press('composer-text');
  await desktop.type('Finish the held reply');
  await desktop.until((s) => s.composition.steer, 'Ready to steer from desktop');
  await desktop.press('steer');
  await desktop.until(
    (s) => s.messages === 6 && s.outcome === 'complete' && !s.running && !s.queue && !s.saving,
    'Execution computer sent the queue with the viewer closed',
    45000,
  );
  const done = saved().messages;
  assert.deepEqual(
    done.filter((m) => m.role === 'user').map((m) => m.blocks[0].text),
    [first, next, following],
  );
  assert.deepEqual(
    done.filter((m) => m.role === 'assistant').map((m) => m.status),
    Array(3).fill('complete'),
  );
  assert.equal(done[1].steering.length, 1);
  assert.equal(messages().length, 0);
  await desktop.shot(name + '-queue-auto');
  await page.goto(url);
  await until((s) => s.ready && s.available === 4, 'Restore paired viewer after queue');
  if ((await state()).messages !== 6) {
    await button('open-nav');
    await button('open-' + id);
  }
  await until(
    (s) => s.messages === 6 && s.outcome === 'complete' && !s.queue && !s.draft,
    'Completed queue on viewer',
  );
  await screen('queue-restored');

  // The desktop now starts the reply. A cancellation must return the
  // phone's messages there exactly once and preserve the current draft.
  await desktop.send('[hold] from desktop');
  await until(
    (s) => s.messages === 8 && s.outcome === 'running' && s.composition.stop,
    'Follow a desktop start',
  );
  const a = 'Again from ' + name;
  const b = 'One more';
  await queue(a, 1);
  await queue(b, 2);
  await screen('queue-before-stop');
  await desktop.until((s) => s.composition.stop && !s.draft, 'Stop button without active draft');
  await desktop.press('submit');
  const returned = a + '\n\n' + b;
  await until(
    (s) => s.outcome === 'cancelled' && !s.queue && s.draft === returned.length && !s.saving,
    'Return both held messages to phone',
  );
  await desktop.until(
    (s) =>
      !s.running &&
      !s.saving &&
      s.outcome === 'cancelled' &&
      !s.queue &&
      s.draft === returned.length,
    'Receive draft without duplicate local restoration',
  );
  assert.equal(saved().messages.length, 8);
  assert.equal(messages().length, 0);
  await screen('queue-returned');
  await button('submit');
  await desktop.until(
    (s) => s.messages === 10 && s.outcome === 'complete' && !s.running && !s.saving,
    'Send returned draft explicitly',
  );
  await until(
    (s) => s.messages === 10 && !s.saving && s.outcome === 'complete' && !s.queue && !s.draft,
    'Confirm final result on viewer',
  );
  assert.equal(saved().messages[8].blocks[0].text, returned);
  console.log(
    name,
    'passed remote queue ownership, sleeping viewer, ordered dispatch, steering, cancellation and draft return',
  );
}
