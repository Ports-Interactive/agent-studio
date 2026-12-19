import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';
import { scroller } from './scroll.mjs';

// Physical input only. Use the visible viewport, including when the form scrolls.
export function preferences({ press, until, page, raw, input, saved }) {
  const visit = async (target) => {
    if (page) {
      await press('open-nav');
      await until((s) => s.drawer && s.controls.settings, 'Open sidebar');
    }
    await press('settings');
    await until((s) => s.page === target && !s.drawer, 'Visit ' + target);
  };
  const show = async (id, panel = false) => {
    const read = () =>
      until((s) => s.controls[id] && (!panel || s.controls['panel-scroll']), 'Find ' + id);
    const start = Date.now();
    for (;;) {
      const s = await read();
      const [x, y, , height] = s.controls[id];
      const [, top, , span] = panel ? s.controls['panel-scroll'] : [0, 62, 0, s.height - 75];
      const center = y + height / 2;
      if (center > top + 9 && center < top + span - 9) return;
      assert(Date.now() - start < 19000, 'Reach ' + id + ' at ' + center);
      // Use the field margin so a long multi-line editor keeps its own position.
      const outside = panel ? s.controls['panel-scroll'][0] + 2 : Math.max(9, x - 8);
      const geom = () => ({ controls: { gutter: [outside, top + 6, 2, span - 12] } });
      await scroller({ state: geom, page, input }, 'gutter')(center - top - span / 2);
    }
  };
  const tap = async (id, panel = false) => {
    await show(id, panel);
    await press(id);
  };
  const key = async (k) =>
    page ? page.keyboard.press(k === 'selectall' ? 'Control+a' : 'Backspace') : input(k);
  const change = async (id, value, panel = false) => {
    await tap(id, panel);
    await pause(140);
    await key('selectall');
    if (value) await raw(value);
    else await key('backspace');
    await pause(175);
  };
  const select = async (provider) => {
    const fleet = saved().meta.fleet;
    const account = fleet.accounts.find(
      (a) => a.provider === provider && (provider !== 'codex' || a.name === 'Codex QA'),
    );
    const id = fleet.connections.find((c) => c.accountId === account.id).id;
    await press('location-2');
    await until((s) => s.composition.agentOpen && s.controls['agent-' + id], 'Find ' + provider);
    await press('agent-' + id);
    await until(
      (s) => !s.composition.agentOpen && s.provider === provider && s.models > 0 && !s.saving,
      'Use ' + provider,
    );
    return id;
  };
  const newChat = async () => {
    await press(page ? 'mobile-new' : 'nav-add');
    await until((s) => !s.messages && !s.draft && s.models > 0, 'New draft');
  };
  return { visit, show, tap, change, select, newChat };
}
