// Exercise initial assistant creation on a phone, through a real disposable
// relay and the private desktop's synthetic Codex connection. The first
// write is refused, the second committed despite losing its response.
import assert from 'node:assert/strict';
import { chromium, webkit } from 'playwright';
import { workflowViewer } from './workflow-journey.mjs';

export async function drafts({ relay, out, until: hostUntil, saved, device, conn }) {
  const list = async () => (await device.call('v1/workflows/list', { since: 0 })).docs;
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  assert.equal((await list()).length, 0);
  assert.equal(saved().chats.length, 0);
  for (const engine of [chromium, webkit]) {
    if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
    const before = await list();
    const prompt = 'Remember the route by ' + engine.name();
    await workflowViewer(engine, relay, out, async ({ page, until, press, shot }) => {
      const open = async () => {
        const first = await until(
          (s) =>
            s.ready &&
            s.available > 0 &&
            s.controls['open-nav'] &&
            s.workflows?.count === before.length,
          'Signed in with prior documents',
        );
        if (!first.workflows.visible) {
          await press('open-nav');
          await press('nav-workflow');
          await until((s) => s.drawer && s.workflows?.scratch, 'Start a blank workflow');
          const { width, height } = page.viewportSize();
          await page.touchscreen.tap(width - 5, height / 2);
        }
        return until(
          (s) => !s.drawer && s.workflows?.visible && s.workflows.scratch && s.controls.submit,
          'Editable workflow draft',
        );
      };
      const first = await open();
      assert.equal(first.draft, 0);
      await press('flow-kind-0');
      await press('location-2');
      await press('agent-' + conn.id);
      let frame = await until(
        (s) =>
          s.provider === 'codex' &&
          s.models > 0 &&
          !s.panel &&
          s.auth === 'ready' &&
          !s.composition.agentOpen,
        'Select synthetic Codex',
      );
      if (frame.controls.expand) {
        await press('expand');
        frame = await until((s) => !s.controls.expand, 'Expand the composer');
      }
      await page.touchscreen.tap(105, frame.controls.submit[1] - 29);
      await page.waitForFunction(() =>
        ['INPUT', 'TEXTAREA'].includes(document.activeElement?.tagName),
      );
      await page.keyboard.insertText(prompt);
      await until((s) => s.draft === prompt.length && !s.saving, 'Keep the unsent workflow draft');
      relay.fault = 'fail-workflow';
      await press('submit');
      await until(
        (s) =>
          s.warning &&
          !s.workflows.binding &&
          s.workflows.scratch &&
          !s.running &&
          !s.saving &&
          s.draft === prompt.length,
        'Refused creation retains the exact draft',
      );
      await shot('workflow-draft-refused');
      assert.equal((await list()).length, before.length);
      assert.equal(saved().chats.length, before.length);
      await page.reload();
      const restored = await open();
      assert.equal(restored.draft, prompt.length);
      assert.equal(restored.provider, 'codex');
      await until((s) => s.models > 0 && s.auth === 'ready', 'Restore the chosen account');
      await shot('workflow-draft-recovered');
      relay.fault = 'lose-workflow';
      await press('submit');
      await until(
        (s) =>
          s.workflows?.editing &&
          s.workflows.count === before.length + 1 &&
          !s.workflows.binding &&
          !s.workflows.error &&
          s.workflows.chat &&
          s.messages === 2 &&
          s.outcome === 'complete' &&
          !s.running &&
          !s.saving &&
          !s.draft,
        'A single saved assistant after the lost receipt',
        45000,
      );
      await shot('workflow-draft-sent');
      const all = await list();
      assert.equal(all.length, before.length + 1);
      const [added] = all.filter((a) => !before.some((b) => a.id === b.id));
      const definition = (await device.call('v1/workflows/read', { ids: [added.id], events: {} }))
        .docs[0];
      assert.equal(definition.kind, 'definition');
      assert.equal(definition.revision, 1);
      const chatId = definition.body.assistant.conversationId;
      await hostUntil(
        (s) =>
          !s.running && !s.saving && s.workflows?.count === all.length && s.chats === all.length,
        'One authoritative chat on the desktop',
        35000,
      );
      const chat = saved().chats.find((c) => c.id === chatId);
      assert(chat);
      assert.equal(chat.settings.connectionId, conn.id);
      assert.equal(chat.messages.length, 2);
      assert.equal(chat.messages[0].blocks[0].text, prompt);
      assert.equal(chat.messages[0].sentBy, undefined);
      assert.equal(chat.messages[1].status, 'complete');
      assert(chat.messages[1].blocks.some((b) => b.text === 'Codex answer'));
      await press('open-nav');
      await press('nav-agent');
      const agent = await until((s) => s.drawer && !s.workflows.visible, 'Return to conversations');
      assert(!agent.controls['open-' + chatId]);
      await press('nav-workflow');
      await until(
        (s) => s.drawer && s.workflows.editing && s.workflows.count === all.length,
        'Return to the same workflow',
      );
      console.log(engine.name(), 'restored the draft and created one verified assistant');
    });
  }
}
