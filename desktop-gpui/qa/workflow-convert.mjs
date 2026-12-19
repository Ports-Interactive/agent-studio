// Convert both kinds through an ordinary local chat. All requests go through
// workspace-native.mjs's isolated provider fixture and temporary storage.
import assert from 'node:assert/strict';

export async function convert({ until, press, send, saved, shot, restart, input }) {
  const { meta, chats } = saved();
  assert.equal(chats.length, 0);
  const account = meta.fleet.accounts.find((a) => a.provider === 'codex');
  const conn = meta.fleet.connections.find((c) => c.accountId === account.id);
  const seen = [];
  for (const dynamic of [false, true]) {
    const label = dynamic ? 'dynamic' : 'static';
    let provider;
    await until((s) => {
      provider = s.provider;
      return !s.messages && s.auth === 'ready' && !s.workflows?.visible;
    }, 'Ordinary new conversation');
    if (provider !== 'codex') {
      await press('location-2');
      await press('agent-' + conn.id);
    }
    await until((s) => s.provider === 'codex' && s.models > 0 && !s.panel, 'Use synthetic Codex');
    const prompt = dynamic ? 'Prepare a delivery brief.' : 'Summarize the morning headlines.';
    await send(prompt);
    await until(
      (s) => s.messages === 2 && !s.running && !s.saving && s.outcome === 'complete',
      'Ordinary answer',
    );
    const original = saved().chats.find((c) => c.messages[0].blocks[0].text === prompt);
    assert(original);
    assert.equal(original.messages[0].sentBy, undefined);
    seen.push(original.id);
    let folded;
    await until((s) => {
      folded = !s.controls['flow-convert'];
      return !folded || s.controls['conversation-actions'];
    }, 'Conversation actions');
    if (folded) await press('conversation-actions');
    await press('flow-convert');
    await until(
      (s) => s.controls['flow-menu-0'] && s.controls['flow-menu-1'],
      'Both conversion modes on the local computer',
    );
    await shot('convert-' + label + '-menu');
    if (dynamic) {
      input('down');
      input('enter');
    } else {
      await press('flow-menu-0');
    }
    await until(
      (s) =>
        s.workflows?.visible &&
        !s.workflows.binding &&
        s.workflows.chat &&
        (dynamic ? s.workflows.dynamic : s.workflows.editing && s.workflows.steps === 1) &&
        s.workflows.count === seen.length &&
        !s.saving &&
        !s.running &&
        s.messages === 4 &&
        s.outcome === 'complete',
      'Convert and keep the same conversation',
      45000,
    );
    await shot('convert-' + label + '-graph');
    const { chats } = saved();
    assert.equal(chats.length, seen.length);
    const chat = chats.find((c) => c.id === original.id);
    assert.deepEqual(chat.messages.slice(0, 2), original.messages);
    assert.equal(chat.messages[2].role, 'user');
    assert.match(
      chat.messages[2].blocks[0].text,
      dynamic
        ? /^This conversation is now an Agent Studio dynamic workflow/
        : /^Turn what we discussed in this conversation/,
    );
    assert.equal(chat.settings.connectionId, conn.id);
    assert.match(
      chat.settings.instructions,
      dynamic ? /orchestrator of an Agent Studio dynamic workflow/ : /workflow [a-f0-9-]{36}/,
    );
    assert.equal(chat.messages[2].sentBy, 'workflow');
    await until(
      (s) =>
        !s.controls['flow-convert'] &&
        !s.controls['chat-history'] &&
        !s.controls['chat-snooze'] &&
        !s.controls['chat-pin'],
      'Only workflow actions remain',
    );
    await press('nav-agent');
    await until(
      (s) =>
        !s.workflows.visible &&
        s.controls.Active &&
        !s.messages &&
        seen.every((id) => !s.controls['open-' + id]),
      'Converted chats stay out of the Agent list',
    );
    if (dynamic) {
      await press(/^active-flow-/);
      await until(
        (s) => s.workflows.dynamic && s.workflows.status === 'running' && s.controls['flow-stop'],
        'Open the active dynamic workflow',
      );
      await press('flow-stop');
      await press('flow-confirm');
      await until((s) => s.workflows.status === 'stopped', 'Stop the synthetic orchestration');
      await press('nav-agent');
    }
  }
  await restart();
  await until(
    (s) => s.workflows?.count === 2 && seen.every((id) => !s.controls['open-' + id]),
    'Restore both chat owners',
  );
  assert.equal(saved().chats.length, 2);
  await press('nav-workflow');
  await until(
    (s) => s.controls['flow-item-0'] && s.controls['flow-item-1'],
    'Restore the static and dynamic entries',
  );
  await shot('converted-library');
  console.log(
    'Verified static and dynamic toolbar conversion, ownership, workflow attribution and restart',
  );
}
