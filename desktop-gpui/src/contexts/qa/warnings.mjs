// Exercise native instruction-size discovery on the desktop and via read_context
// from two separate Viewer sessions. Only the fresh CLI catalogue is synthetic.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, realpathSync, unlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';

export async function warnings({ out, press, shot, saved, input, state, until, type, page, chat, open }) {
  const profile = join(out, 'workspace', 'profile');
  const home = chat.settings.connectionId;
  for (const id of [home, chat.id]) assert.match(id, /^[a-f0-9-]{36}$/i);
  assert.equal(readFileSync(join(profile, '.context-lab'), 'utf8'), 'isolated');
  const user = join(profile, 'profiles', 'codex', home);
  const project = join(profile, 'standalone', chat.id);
  for (const path of [profile, user, project]) assert.equal(realpathSync(path), path);
  const userFile = join(user, 'AGENTS.override.md');
  const projectFile = join(project, 'AGENTS.override.md');
  const key = 'instruction-warnings';
  const digest = createHash('sha256').update('device\0' + key).digest('hex');
  const pref = join(profile, 'prefs-' + digest + '.json');
  const local = async () => {
    const data = page
      ? await page.evaluate((k) => localStorage.getItem('agent-studio.' + k), key)
      : existsSync(pref) && readFileSync(pref, 'utf8');
    return data ? JSON.parse(data).map((text) => JSON.parse(text)) : [];
  };
  const inspect = async (count, cut) => {
    await open();
    const frame = await until(
      (s) => s.contexts?.visible && !s.contexts.busy && !s.contexts.error &&
        s.contexts.warnings === count && s.contexts.cut === cut && s.contexts.count,
      'Inspect ' + count + ' large files with cut=' + cut,
      40000,
    );
    if (page) assert(!frame.controls['model-context'], 'Hide the actions menu behind the dialog');
    assert.equal(frame.contexts.badge, cut ? 'Instruction files cut' : count ? 'Large instruction files' : null);
    assert.deepEqual(frame.contexts.cuts, cut ? ['Codex reads the first 64 KB'] : []);
    assert.equal(Boolean(frame.controls['context-dismiss']), count > Number(cut));
  };
  const close = async (count) => {
    await press('context-close');
    return until((s) => !s.contexts?.visible && s.contexts?.warnings === count && !s.saving,
      'Retain badge with inventory closed');
  };
  const staged = [];
  const stage = (path, bytes) => {
    writeFileSync(path, 'a'.repeat(bytes), { flag: 'wx' });
    staged.push(path);
  };
  try {
    assert.deepEqual(await local(), []);
    stage(userFile, 50000);
    // Only observe the estimate operator, never capture text input or
    // replace the raster. The current Geist subset lacks this glyph.
    if (page) await page.evaluate(() => {
      const originals = [];
      window.estimateInk = 0;
      for (const ctx of [globalThis.CanvasRenderingContext2D, globalThis.OffscreenCanvasRenderingContext2D]) {
        if (!ctx) continue;
        const fill = ctx.prototype.fillText;
        originals.push(() => { ctx.prototype.fillText = fill; });
        ctx.prototype.fillText = function (text, ...args) {
          const result = fill.call(this, text, ...args);
          if (text === '≈' && !this.canvas.isConnected) {
            const { width, height } = this.canvas;
            const { data } = this.getImageData(0, 0, width, height);
            for (let n = 3; n < data.length; n += 4) {
              if (data[n]) window.estimateInk++;
            }
          }
          return result;
        };
      }
      window.restoreCanvas = () => originals.forEach((restore) => restore());
    });
    await inspect(1, false);
    await shot('context-large');
    if (page) {
      const ink = await page.evaluate(() => {
        window.restoreCanvas();
        return window.estimateInk;
      });
      assert(ink > 0, 'The fallback canvas must paint the estimate operator');
    }
    const before = await close(1);
    if (!before.draft) {
      await press('composer-text');
      await type('Keep this draft');
    }
    const { draft } = await until((s) => s.draft && !s.saving, 'Keep text under the warning');
    if (page) assert(before.controls['conversation-actions']);
    else assert(before.controls['model-context']);
    await shot('context-badge');
    stage(projectFile, 400978);
    await inspect(2, true);
    await shot('context-cut');
    await press('context-dismiss');
    await until(
      (s) => s.contexts?.warnings === 1 && s.contexts.cut && !s.controls['context-dismiss'],
      'Only the clipped instruction stays',
    );
    await shot('context-remaining');
    const closed = await close(1);
    assert.equal(closed.draft, draft);
    const due = Date.now() + 10000;
    while (!(await local()).length) {
      assert(Date.now() < due, 'Save the dismissal on this device');
      await pause(60);
    }
    assert.deepEqual(await local(), [[home, userFile, 'large']]);
    assert(!JSON.stringify(saved().meta).includes(userFile));
    if (page) {
      await page.reload();
      await until((s) => s.ready && s.relay === 'Connected' && s.controls?.['open-nav'],
        'Restore verified viewer after dismissal', 45000);
    } else {
      input('reload');
      await until((s) => s.window.reloads > closed.window.reloads && s.draft === draft, 'Restore native window');
    }
    await inspect(1, true);
    await close(1);
    writeFileSync(projectFile, 'Short.\n');
    await inspect(0, false);
    await shot('context-fits');
    const end = await close(0);
    assert.equal(end.draft, draft);
    assert.deepEqual(await local(), [[home, userFile, 'large']]);
    console.log('Verified large and cut files, local dismissal, restore, draft and corrected instruction size.');
  } finally {
    for (const path of staged) unlinkSync(path);
  }
}
