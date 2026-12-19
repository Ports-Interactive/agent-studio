// Native receives app-server events from the deterministic CLI. Both clients
// must fetch the command record from the actual host, never from the transcript.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';

const findChat = (saved, text) => saved().chats.find((c) => c.messages[0].blocks[0].text === text);
const finished = (s) => !s.running && s.outcome === 'complete' && s.messages === 2 && !s.saving;

export async function seedHistory({ press, until, send, saved }) {
  for (const text of ['[delegation]', '[history]']) {
    if (text === '[history]') {
      await press('nav-add');
      await until((s) => !s.messages && s.provider === 'codex', 'New chat for recorded output');
    }
    await send(text);
    await until(finished, 'Save ' + text);
    const reply = findChat(saved, text).messages[1];
    const tools = reply.blocks.flatMap((b) => (b.tool ? [b.tool] : []));
    if (text === '[history]') {
      assert(
        reply.fileChanges.edits.some((e) => e.files.some((f) => f.path === 'src/timetable.ts')),
      );
      assert.equal(reply.plan.steps.length, 2);
      assert(tools.some((t) => t.output && t.command === 'npm test'));
      assert(
        !JSON.stringify(reply).includes('All routes confirmed.'),
        'Tool output escaped into a conversation',
      );
    } else {
      assert(tools.some((t) => t.agents?.some((a) => a.result?.includes('08:45'))));
    }
  }
}
export async function history({ press, until, shot, state, saved, page, name, input }) {
  const recorded = findChat(saved, '[history]'),
    team = findChat(saved, '[delegation]');
  const key = (s, kind) =>
    Object.keys(s.controls)
      .filter((k) => k.startsWith('work-' + kind + '-'))
      .sort((a, b) => s.controls[a][1] - s.controls[b][1])[0];
  const wait = async (kind) => {
    await until((s) => key(s, kind), 'Work history ' + kind, 9500);
    return key(await state(), kind);
  };
  const open = async (kind) => {
    const id = await wait(kind);
    const s = await state();
    const [x, y, w, h] = s.controls[id];
    assert(
      y + h / 2 > 0 && y + h / 2 < s.height && x + w / 2 < s.width,
      'Control outside viewport ' + id + ' at ' + [x, y, w, h],
    );
    await press(id);
    await pause(260);
  };
  const select = async (chat) => {
    if (page && !(await state()).drawer) await press('open-nav');
    await press('open-' + chat.id);
    await until(
      (s) => !s.drawer && s.controls['time-report-' + chat.messages[1].id],
      'Recorded reply loaded',
    );
    await pause(280);
  };
  await select(recorded);
  await wait('Plan');
  await shot('history-collapsed');
  assert(!key(await state(), 'Recorded'));
  await open('History');
  await open('Group');
  await wait('Tool');
  await shot('history-open');
  const tapped = await wait('Tool');
  const top = (await state()).controls[tapped][1];
  await open('Tool');
  await wait('Recorded');
  await shot('history-output');
  await until(
    (s) => s.controls[tapped] && Math.abs(top - s.controls[tapped][1]) < 2,
    'Expanding and loading recorded output preserves the command row',
    2500,
  );
  await open('Tool');
  await open('History');
  await open('Files');
  await wait('File');
  await open('File');
  await shot('history-diff');
  await open('Plan');
  await until((s) => !key(s, 'File'), 'Only one footer panel');
  await shot('history-plan');
  await press('time-' + recorded.messages[1].id);
  await pause(250);
  await wait('Receipt');
  await shot('history-usage');
  await select(team);
  await open('History');
  await open('Group');
  await open('Agent');
  await wait('CloseAgent');
  await wait('AgentCloseFocus');
  if (page) {
    const frame = await state();
    const controls = frame.controls;
    assert(!controls['docked-panel'] && !controls['resize-document'], 'Phone uses a single panel');
    const [x, y, w, h] = controls['agent-drawer'];
    assert(
      Math.abs(x) < 1 &&
        Math.abs(y) < 1 &&
        Math.abs(frame.width - w) < 1 &&
        Math.abs(frame.height - h) < 1,
      'Narrow drawer covers the window',
    );
    await wait('AgentFocus');
    await page.keyboard.press('Tab');
    await wait('AgentScrollFocus');
    await shot('history-agent-focus');
    await page.keyboard.press('Shift+Tab');
    await wait('AgentCloseFocus');
    await page.keyboard.press('Shift+Tab');
    await until(
      (s) => key(s, 'AgentFocus') && !key(s, 'AgentCloseFocus'),
      'Shift Tab wraps inside the drawer',
    );
    await page.keyboard.press('Tab');
    await wait('AgentCloseFocus');
    await page.keyboard.press('Escape');
    await until(
      (s) => !key(s, 'CloseAgent') && !s.controls['agent-drawer'],
      'Escape closes the drawer',
    );
    await open('Agent');
    await wait('AgentCloseFocus');
  } else {
    const { checkCards } = await import('../src/scroll/dock.mjs');
    const { panel: first } = checkCards(await state());
    const artifact = (await state()).viewer.width;
    await press('resize-document');
    await until((s) => !s.drag, 'Focus the sub-agent resize handle');
    input('left');
    await until(
      (s) => s.controls['resize-document-focus'] && s.controls['docked-panel']?.[2] > first[2] + 8,
      'Resize the sub-agent dock from the keyboard',
    );
    const { panel: resized } = checkCards(await state());
    assert.equal(
      (await state()).viewer.width,
      artifact,
      'An agent resize leaves the artifact width alone',
    );
    await select(recorded);
    assert(!(await state()).controls['docked-panel'], 'Panel belongs to its chat');
    await select(team);
    await wait('CloseAgent');
    const { panel: restored } = checkCards(await state());
    assert(Math.abs(resized[2] - restored[2]) < 1, 'Restore agent width on return');
    assert(!key(await state(), 'AgentCloseFocus'), 'An already docked panel does not take focus');
  }
  await shot('history-agent');
  await open('CloseAgent');
  await until((s) => !key(s, 'CloseAgent') && key(s, 'Agent'), 'Close without collapsing work');
  await select(recorded);
  assert(!key(await state(), 'Tool'));
  await select(team);
  await wait('Agent');
  console.log(
    name || 'Windows',
    'Recorded host output, diff, plan, usage, agent panel and chat-local disclosures passed',
  );
}
