// The hidden test desktop creates a fresh marked profile and supplies its
// own HOME and USERPROFILE to both GPUI and the host. Only synthetic children
// of that home are opened, even when this driver runs on the paired Viewer.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, realpathSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export function stageProjects(profile) {
  assert(existsSync(join(profile, '.studio-qa')), 'Use the isolated, new test profile');
  if (!existsSync(join(profile, '.fixture-metadata'))) {
    writeFileSync(join(profile, '.fixture-metadata'), '1', { flag: 'wx' });
  }
  const home = join(profile, 'home');
  assert.equal(realpathSync(home), home);
  const projects = join(home, 'Projects');
  mkdirSync(projects);
  for (const name of ['.private', 'archive', 'studio', 'tools']) mkdirSync(join(projects, name));
  for (const name of ['studio', 'tools']) mkdirSync(join(projects, name, '.git'));
  for (const name of ['untitled', 'résumé']) mkdirSync(join(projects, 'studio', name));
}

function accounts(saved, provider) {
  const fleet = saved().meta.fleet;
  return fleet.accounts
    .filter((a) => a.provider === provider)
    .map((a) => 'agent-' + fleet.connections.find((c) => c.accountId === a.id).id);
}
async function journey({ press, shot, until, type, key, state, saved, phone, send, tag, page }) {
  const wait = async (fn, title) => {
    await until(fn, title, 30000);
    return await state();
  };
  const control = (id) => wait((s) => s.controls[id], 'Show ' + id);
  const tap = async (id) => {
    await control(id);
    await press(id);
  };
  const folder = (fn, title) =>
    wait((s) => s.composition?.folder && fn(s.composition.folder, s.controls), title);
  const ready = (count) =>
    folder(
      (d, c) =>
        !d.loading &&
        !d.filtering &&
        d.canUse &&
        d.count === count &&
        c['folder-use'] &&
        (!count || c['folder-entry-0']),
      'List ' + count + ' visible project folders',
    );
  const choice = (x) =>
    wait(
      (s) => !s.panel && !s.composition.choosing && s.composition.project === x,
      'Use ' + (x ? 'verified project' : 'Standalone'),
    );
  const menu = async () => {
    await tap('location-1');
    await control('project-browse');
    assert((await state()).controls['project-standalone']);
  };
  const open = async () => {
    await menu();
    await tap('project-browse');
    await folder(
      (d, c) => !d.loading && !d.filtering && d.canUse && c['folder-filter'],
      'Browse the synthetic home',
    );
  };
  if (phone) await tap('mobile-new');
  await wait(
    (s) => s.composition?.scratch && s.models > 0 && s.available === 4 && !s.composition.project,
    'Fresh Standalone',
  );
  await shot('toolbar-fresh');
  const row = (await state()).controls;
  assert(row['location-0'] && row['location-1'] && row['location-2']);
  for (let i = 0; i < 3; i++) {
    const [left, top, width, height] = row['location-' + i];
    assert(left >= 0 && width > 18 && height >= 28);
    if (i) {
      const prev = row['location-' + (i - 1)];
      assert(left >= prev[0] + prev[2]);
      assert.equal(top, prev[1]);
    }
  }
  await tap('location-0');
  const env = 'env-' + saved().meta.fleet.computers[0].id;
  await control(env);
  await shot('toolbar-computer');
  await key('escape');
  await wait((s) => !s.controls[env], 'Dismiss computer');
  await menu();
  await shot('toolbar-project');
  await key('escape');
  await wait((s) => !s.controls['project-browse'], 'Dismiss project');
  const codex = accounts(saved, 'codex');
  assert.equal(codex.length, 2);
  const claude = accounts(saved, 'claude')[0];
  await tap('location-2');
  await wait(
    (s) => s.composition.agentOpen && s.controls[claude] && codex.every((id) => s.controls[id]),
    'Available accounts',
  );
  await shot('toolbar-agent');
  await tap(claude);
  await wait(
    (s) => s.provider === 'claude' && !s.composition.agentOpen && !s.saving && s.models > 0,
    'Select Claude',
  );
  await tap('location-2');
  await tap(codex[0]);
  await wait(
    (s) => s.provider === 'codex' && !s.composition.agentOpen && !s.saving && s.models > 0,
    'Select Codex',
  );
  if (phone) {
    await tap('conversation-actions');
    await control('chat-settings');
    await shot('toolbar-actions');
    await key('escape');
    await wait((s) => !s.controls['chat-settings'], 'Dismiss conversation actions');
  }
  await open();
  await shot('folder-home');
  await tap('folder-filter');
  await type('Projects');
  await ready(1);
  await key('enter');
  await ready(3);
  await shot('folder-projects');
  await tap('folder-hidden');
  await ready(4);
  await shot('folder-hidden');
  await tap('folder-hidden');
  await ready(3);
  await tap('folder-filter');
  await type('no folder');
  await ready(0);
  await shot('folder-no-results');
  await key('escape');
  await ready(3);
  await tap('folder-filter');
  await key('down');
  await folder((d) => d.cursor === 0, 'Filter to first folder');
  await key('end');
  await folder((d) => d.cursor === 2, 'Last folder');
  await key('up');
  await folder((d) => d.cursor === 1, 'Previous folder');
  await key('enter');
  await ready(2);
  if (!phone) {
    await key('altup');
  } else {
    await tap('folder-up');
  }
  await ready(3);
  await tap('folder-path');
  await control('folder-editor');
  await shot('folder-editor');
  await type('~/Projects/no-such-folder');
  await key('enter');
  await folder(
    (d, c) => d.error && !d.canUse && !c['folder-use'],
    'Invalid folder cannot be accepted',
  );
  await shot('folder-bad-path');
  await tap('folder-cancel-edit');
  await tap('folder-path');
  await control('folder-editor');
  await type('~/Projects/studio');
  await key('enter');
  await ready(2);
  await shot('folder-recovered');
  await tap('folder-use');
  await choice(true);
  await menu();
  await control('project-1');
  await shot('folder-recent');
  await tap('project-standalone');
  await choice(false);
  await menu();
  await tap('project-1');
  await choice(true);
  await open();
  await ready(2);
  await tap('cancel-folder');
  await choice(true);
  const prompt = 'Project from ' + tag;
  await send(prompt);
  await wait(
    (s) => s.messages === 2 && s.outcome === 'complete' && !s.saving && !s.running,
    'Send to the chosen project',
  );
  const chat = () => saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === prompt);
  if (phone) await untilDesktop();
  async function untilDesktop() {
    const start = Date.now();
    while (!chat()?.messages[1]) {
      assert(Date.now() - start < 30000, 'Receive paired chat');
      await new Promise((r) => setTimeout(r, 200));
    }
  }
  assert.match(chat().location.path, /[/\\]Projects[/\\]studio$/);
  const icon = () => saved().meta.folderIcons?.find((icon) => icon.path === chat().location.path);
  const limit = Date.now() + 30000;
  while (!icon()) {
    assert(Date.now() < limit, 'A verified catalog response must reach the owning host');
    await new Promise((r) => setTimeout(r, 200));
  }
  assert.equal(icon().icon, 'code');
  assert.equal(icon().environmentId, chat().location.environmentId);
  assert.equal(icon().source.provider, 'codex');
  await tap('location-2');
  const limited = await wait(
    (s) => s.composition.agentOpen && s.controls[codex[1]],
    'Switch accounts in an existing chat',
  );
  assert(!limited.controls[claude]);
  await tap(codex[1]);
  await control('next-account');
  await shot('toolbar-switched');
  await tap('next-account');
  await tap(codex[0]);
  await wait(
    (s) => !s.composition.agentOpen && !s.controls['next-account'],
    'Return to prior account',
  );
  if (phone) await tap('conversation-actions');
  await control('chat-pin');
  await control('chat-snooze');
  await control('chat-history');
  await control('chat-time');
  await control('model-context');
  await shot('toolbar-active');
  const pressed = async (name, value) => {
    if (!page) return;
    const toggle = page.getByRole('button', { name, exact: true, pressed: value });
    await toggle.waitFor({ timeout: 8000 });
    assert.equal(await toggle.getAttribute('aria-pressed'), String(value));
  };
  await pressed('Snooze', false);
  await pressed('Pin', false);
  const activeId = chat().id;
  for (const pinned of [true, false]) {
    await tap('chat-pin');
    if (phone) {
      await wait((s) => !s.controls['chat-pin'], 'Close the folded toolbar');
      await tap('conversation-actions');
      await control('chat-pin');
    }
    await pressed('Pin', pinned);
    const end = Date.now() + 30000;
    while (!!saved().meta.pins?.some((p) => p.conversationId === activeId) !== pinned) {
      assert(Date.now() < end, 'Persist pin state ' + pinned);
      await new Promise((r) => setTimeout(r, 160));
    }
    if (pinned) await shot('toolbar-pinned');
  }
  if (phone) await key('escape');
  await tap('location-1');
  assert(!(await state()).controls['project-browse'], 'Saved chats stay in their project');
}
export async function nativeProjects({ press, until, raw, input, state, saved, send, shot }) {
  await journey({
    press,
    until,
    shot,
    type: raw,
    key: input,
    state,
    saved,
    send,
    tag: 'Windows',
    phone: false,
  });
}
export async function viewerProjects({ button, until, page, state, screen, desktop, type, name }) {
  const keys = { down: 'ArrowDown', up: 'ArrowUp', end: 'End', escape: 'Escape', enter: 'Enter' };
  // The first layout report is emitted during prepaint. Let the browser
  // install the new hit regions and transfer focus from the software-keyboard
  // input before targeting a newly opened menu or sending the next list key.
  const presented = () =>
    page.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))),
    );
  await journey({
    press: async (id) => {
      if (id === 'project-browse') await presented();
      await button(id);
    },
    until,
    shot: screen,
    type: (text) => page.keyboard.insertText(text),
    key: async (k) => {
      if (k === 'end') await presented();
      await page.keyboard.press(keys[k]);
    },
    state,
    saved: desktop.saved,
    send: async (text) => {
      await type(text);
      await button('submit');
    },
    tag: name,
    page,
    phone: true,
  });
}
