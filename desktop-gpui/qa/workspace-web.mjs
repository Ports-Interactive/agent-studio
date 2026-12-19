// Imported by workspace-native.mjs --paired, after signing a private desktop into
// the same disposable relay. Actions use the real GPUI hit regions and keyboard.
import { chromium, webkit } from 'playwright';
import { content } from './content-web.mjs';
import { launch, phone } from './phone.mjs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';

import { placed } from './position.mjs';
import { replyJourney } from './reply-journeys.mjs';

export async function exerciseViewer(desktop) {
  const { relay, out } = desktop;
  for (const engine of [chromium, webkit]) {
    const name = engine.name();
    if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== name) continue;
    const browser = await launch(engine);
    const ctx = await browser.newContext(desktop.drawer
      ? { ...phone, viewport: { width: desktop.drawer.width, height: 844 } }
      : phone);
    const page = await ctx.newPage();
    const errors = [];
    const scrub = (s) =>
      String(s)
        .replaceAll(relay.key, '[fixture]')
        .replace(/[a-f0-9]{48,}/gi, '[redacted]');
    page.on('pageerror', (e) => {
      const message = scrub(e.stack || e.message || e);
      console.log('Page exception', e.name, JSON.stringify(message));
      errors.push(message);
    });
    page.on('console', (m) => {
      if (m.type() === 'error') console.log('Page console', scrub(m.text()));
    });
    const state = () => page.evaluate(() => window.studioFrame);
    const screen = async (stage) => {
      if (process.argv.includes('--administration') && (stage === 'failure' || (await state())?.administration?.dialog === 'Key')) return;
      await page.waitForTimeout(280);
      const path = join(out, name + '-' + stage + '.png');
      // An event reaching Rust doesn't prove the GPU presented a frame. Wait
      // for the compositor without injecting an input that might fix a blank.
      const deadline = Date.now() + 5500;
      let blank = 0;
      for (;;) {
        const screenshot = await page.screenshot({ path, scale: 'css' });
        const painted = await page.evaluate(async (png) => {
          const image = new Image();
          image.src = 'data:image/png;base64,' + png;
          await image.decode();
          const node = document.createElement('canvas');
          node.width = image.width;
          node.height = image.height;
          const brush = node.getContext('2d');
          brush.drawImage(image, 0, 0);
          const { data } = brush.getImageData(0, 0, image.width, image.height);
          return new Set(new Uint32Array(data.buffer)).size > 16;
        }, screenshot.toString('base64'));
        if (painted) break;
        blank++;
        assert(Date.now() < deadline, name + ' ' + stage + ' stayed blank');
        await pause(150);
      }
      console.log(name, stage, blank ? 'compositor retries ' + blank : '');
    };
    const until = async (predicate, what, ms = 18000) => {
      const start = Date.now();
      while (Date.now() - start < ms) {
        const frame = await state();
        if (frame && predicate(frame)) return frame;
        if (errors.length) throw Error(what + ' ' + errors.join('\n'));
        await pause(75);
      }
      throw Error(what);
    };
    const button = async (key) => {
      const frame = await until((s) => s.controls?.[key], 'Locate ' + key, 8000);
      const [x, y, w, h] = frame.controls[key];
      assert(w > 0 && h > 0);
      await page.touchscreen.tap(x + w / 2, y + h / 2);
    };
    const login = async (key) => {
      const frame = await until(
        (s) => !s.ready && s.relay === 'Disconnected' && s.controls?.pair,
        'Login page',
      );
      assert(!frame.controls.submit && !frame.controls['open-nav']);
      const [x, y, w] = frame.controls.pair;
      await page.touchscreen.tap(x + w / 2, y - 29);
      await page.keyboard.insertText(key);
      await pause(150);
      await button('pair');
    };
    const type = async (text) => {
      let frame = await state();
      if (frame.controls.expand) {
        await button('expand');
        frame = await until((s) => !s.controls.expand, 'Expand composer');
      }
      const [, y] = frame.controls.submit;
      await page.touchscreen.tap(105, y - 29);
      await page.keyboard.insertText(text);
      await until(
        (s) => s.draft === new TextEncoder().encode(text).byteLength,
        'Type into composer',
        5500,
      );
    };
    const forms = async (chat) => {
      const saved = () => desktop.saved().chats.find((c) => c.id === chat.id);
      await type('[question]');
      await button('submit');
      await until((s) => s.controls['answer-0'] && !s.saving, 'Remote question');
      await button('answer-0');
      await screen('question');
      await button('submit-answers');
      await until((s) => s.outcome === 'complete' && s.messages === 10, 'Answered');
      await desktop.until(
        (s) => s.messages === 10 && s.outcome === 'complete' && !s.saving,
        'Remote answer saved',
      );
      const receipt = saved().messages[9].questions[0];
      assert.equal(receipt.status, 'answered');
      assert.deepEqual(receipt.response.answers, [{ id: 'paint', values: ['Blue'] }]);
      await type('[form]');
      await button('submit');
      const form = await until((s) => s.controls['interview-field-0'], 'Private form from host');
      const [x, y, width, height] = form.controls['interview-field-0'];
      await page.touchscreen.tap(x + width / 2, y + height - 16);
      await page.keyboard.insertText('Horizon');
      await screen('form');
      assert.equal((await state()).draft, 0);
      await button('interview-accept');
      await until(
        (s) => s.messages === 12 && s.outcome === 'complete' && !s.saving,
        'Submit to originating connection',
      );
      await desktop.until(
        (s) => s.messages === 12 && s.outcome === 'complete' && !s.saving,
        'Remote form saved',
      );
      const result = saved();
      assert.equal(result.messages[11].elicitations[0].status, 'accepted');
      assert(!/Horizon|Enter a project|requestedSchema/.test(JSON.stringify(result)));
      await screen('resolved');
      await type('[plan]');
      if (!(await state()).plan) {
        await button('plan-mode');
        await button('mode-plan');
      }
      await until((s) => s.plan, 'Select Plan');
      await button('submit');
      await until(
        (s) => s.messages === 14 && s.controls['implement-plan'] && !s.saving,
        'Completed remote plan',
      );
      const draft = 'Keep this draft';
      await type(draft);
      await screen('proposal');
      await button('implement-plan');
      await until(
        (s) =>
          s.messages === 16 &&
          !s.plan &&
          s.draft === draft.length &&
          s.outcome === 'complete' &&
          !s.saving,
        'Build the plan with draft still in composer',
      );
      await desktop.until(
        (s) => s.messages === 16 && s.outcome === 'complete' && !s.saving,
        'Save Build turn on originating computer',
      );
      const messages = saved().messages;
      assert.equal(messages[14].blocks[0].text, 'Please implement the plan.');
      assert(messages[13].settings.planMode && !messages[15].settings.planMode);
      await screen('implementation');
    };
    const images = async (chat) => {
      const relative = engine === chromium ? 'icon-192.png' : 'icon-512.png';
      const file = fileURLToPath(new URL('../../static/icons/' + relative, import.meta.url));
      const original = readFileSync(file);
      const hash = createHash('sha256').update(original).digest('hex');
      const writes = () => relay.counts.get('PUT /v1/images/' + hash) ?? 0;
      const before = writes();
      if ((await state()).controls.expand) await button('expand');
      await until(
        (s) => s.models > 0 && s.controls['fast-mode'] && s.controls['attach-image'],
        'Restore model capabilities',
      );
      const chosen = page.waitForEvent('filechooser', { timeout: 8500 });
      await button('attach-image');
      await (await chosen).setFiles([file, file]);
      await until(
        (s) => s.attachments === 2 && s.uploads === 0 && s.pictures > 0,
        'Multiple local attachments',
      );
      assert.equal(writes(), before);
      await screen('attachments');
      await button('preview-0');
      await until((s) => s.preview, 'Open local image');
      await screen('local-image');
      await button('close-picture');
      await button('remove-0');
      await until((s) => s.attachments === 1, 'Remove one of two equal attachments');
      const transfer = async (kind) =>
        page.evaluate(
          async ({ name, kind }) => {
            const transfer = new DataTransfer();
            transfer.items.add(
              new File([await (await fetch('/' + name)).blob()], name, { type: 'image/png' }),
            );
            const event = new Event(kind, { bubbles: true, cancelable: true });
            Object.defineProperty(event, kind === 'paste' ? 'clipboardData' : 'dataTransfer', {
              value: transfer,
            });
            return !document.querySelector('canvas').dispatchEvent(event);
          },
          { name: relative, kind },
        );
      assert(await transfer('dragover'));
      assert(await transfer('drop'));
      await until((s) => s.attachments === 2 && !s.uploads, 'Drop');
      assert(await transfer('paste'));
      await until((s) => s.attachments === 3 && !s.uploads, 'Paste');
      await button('remove-2');
      await until((s) => s.attachments === 2, 'Remove paste');
      assert.equal(writes(), before);
      await button('submit');
      await until(
        (s) => !s.attachments && !s.saving && s.outcome === 'complete' && s.messages === 8,
        'Image-only answer',
        30000,
      );
      await screen('image-reply');
      await desktop.until(
        (s) => s.messages === 8 && !s.saving && s.outcome === 'complete',
        'Persist image-only chat',
        25000,
      );
      const saved = desktop.saved().chats.find((c) => c.id === chat.id);
      const refs = saved.messages[6].images;
      assert.equal(refs.length, 2);
      assert.notEqual(refs[0].id, refs[1].id);
      for (const ref of refs) {
        assert.deepEqual(ref, {
          hash,
          id: ref.id,
          name: relative,
          mediaType: 'image/png',
          bytes: original.length,
        });
      }
      assert.equal(writes() - before, 1);
      const thumbnail = 'image-' + refs[1].id;
      await desktop.until(
        (s) => s.pictures >= 1 && !s.reader.glide && s.controls[thumbnail],
        'Native decoded image after following the reply',
        18000,
      );
      await placed(desktop.until, thumbnail);
      await desktop.press(thumbnail);
      await desktop.until((s) => s.preview, 'Full native preview');
      await desktop.shot(name + '-native-preview');
      await desktop.press('close-picture');
      await page.reload();
      await until((s) => s.ready && s.available === 4, 'Reload for image', 30000);
      if ((await state()).messages !== 8) {
        await button('open-nav');
        await button('open-' + chat.id);
      }
      await until((s) => s.pictures > 0 && s.messages === 8, 'Restore image from hash');
      await placed(until, 'image-' + refs[0].id);
      await button('image-' + refs[0].id);
      await screen('cached-preview');
      await button('close-picture');
      await until((s) => !s.preview, 'Close image');
    };
    try {
      if (process.argv.includes('--relay-versions')) relay.fault = 'old-storage';
      if (process.argv.includes('--appearance-product')) {
        const { prepareAppearance } = await import('./appearance-product.mjs');
        await prepareAppearance(page);
      }
      await page.goto(relay.origin + '/?qa=1');
      await until(
        (s) => s.relay === 'Disconnected' && s.controls?.pair,
        'First signed-out frame',
        45000,
      );
      await screen('login');
      await button('install');
      await button('install-viewer');
      await screen('install');
      assert(!(await state()).controls['windows-installer']);
      await button('close-install');
      await button('toggle-key');
      await button('toggle-key');
      const bad = page.waitForResponse(
        (r) =>
          r.request().method() === 'POST' &&
          r.url().startsWith(relay.origin + '/v1/') &&
          [400, 401, 403].includes(r.status()),
        { timeout: 8500 },
      );
      await login('bad-fixture-input'.repeat(3));
      await bad;
      await until(
        (s) => !s.ready && s.relay === 'Disconnected' && s.controls.pair,
        'Reject bad workspace key',
      );
      assert.equal((await state()).chats, 0);
      const nextPage = process.argv.includes('--chat-collisions') ? relay.pauseMetadata(true, 'chats', 1) : undefined;
      await login(relay.key);
      if (nextPage) {
        const { interruptedRead } = await import('../src/administration/qa/collisions.mjs');
        await interruptedRead({ relay, name, page, nextPage, shot: screen, until }, desktop.saved().chats.length);
      }
      if (process.argv.includes('--first-send')) {
        const { firstViewer } = await import('../src/composition/header/first-send.mjs');
        await firstViewer({ desktop, name, page, button, type, screen, until });
        assert.deepEqual(errors, []);
        continue;
      }
      // Existing journeys start with an assigned synthetic account. On
      // first pairing, create that conversation through the normal + action.
      // Do not replace a restored draft, selection or local preference.
      const initial = await until(
        (s) => s.ready && s.available === 4 && s.composition?.projectsReady,
        'Receive fleet and device-local project choices',
      );
      if (initial.composition.scratch && !initial.composition.placed &&
          !initial.draft && !initial.attachments && !initial.uploads) {
        await button(initial.controls['mobile-new'] ? 'mobile-new' : 'nav-add');
      }
      const ready = await until(
        (s) => s.ready && s.available === 4 && s.models > 0,
        'Receive fleet',
      );
      await screen('welcome');
      if (process.argv.includes('--viewer-drafts')) {
        const { viewerDrafts } = await import('../src/administration/qa/draft-journey.mjs');
        await viewerDrafts({ relay, name, page, desktop, press: button, shot: screen, state, type, until });
        assert.deepEqual(errors, []);
        continue;
      }
      if (nextPage) {
        const { collision } = await import('../src/administration/qa/collisions.mjs');
        await collision({ relay, name, page, desktop, saved: desktop.saved, press: button,
          shot: screen, until, raw: text => page.keyboard.insertText(text) });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--viewer-handoff')) {
        const { transfer } = await import('../src/administration/qa/transfer.mjs');
        await transfer({ relay, name, page, desktop, press: button, shot: screen, until });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--legacy-images')) {
        const { legacyImages } = await import('../src/administration/qa/photos.mjs');
        await legacyImages({ relay, name, page, desktop, press: button, shot: screen, until, state });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--relay-versions')) {
        const { viewerVersions } = await import('../src/administration/qa/versions.mjs');
        await viewerVersions({ relay, name, page, desktop, press: button, shot: screen, until, state, type });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--unclaimed')) {
        const { observer } = await import('./unclaimed.mjs');
        await observer({ relay, name, browser, desktop, press: button, shot: screen, until, type });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--relay-jobs')) {
        const { remoteJobs } = await import('../src/administration/qa/jobs.mjs');
        await remoteJobs({ relay, name, desktop, press: button, shot: screen, until, type });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--remote-controls')) {
        const { remoteControls } = await import('../src/administration/qa/remote-controls.mjs');
        await remoteControls({ relay, name, desktop, press: button, shot: screen, state, page, until });
        assert.deepEqual(errors, []);
        continue;
      }
      if (replyJourney) {
        await replyJourney({
          name, page, state, until, press: button, saved: desktop.saved, profile: desktop.profile, out,
          shot: screen, type, raw: text => page.keyboard.insertText(text), relay,
        });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--persistent')) {
        const { persistent }=await import('./persistent.mjs');
        await persistent({name,page,state,until,press:button,saved:desktop.saved,profile:desktop.profile,shot:screen,
          send:async text=>{await type(text);await button('submit');}});
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--takeover')) {
        const { handoff }=await import('./handoff.mjs');
        await handoff({name,page,state,until,press:button,saved:desktop.saved,profile:desktop.profile,shot:screen,
          send:async text=>{await type(text);await button('submit');}});
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--queue')) {
        const { queuedMessages } = await import('./queue.mjs');
        await queuedMessages({desktop, page, name, type, button, until, state, screen});
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--compaction')) {
        const { compaction } = await import('./compaction.mjs');
        await compaction({ relay, name, page, state, until, press:button, saved:desktop.saved, shot:screen,
          raw:text=>page.keyboard.insertText(text), typeDraft:type,
          send:async prompt=>{ await type(prompt); await button('submit'); } });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--relay-lifecycle')) {
        const { viewerLifecycle } = await import('../src/administration/qa/lifecycle.mjs');
        await viewerLifecycle({
          relay, page, name, press: button, shot: screen, until, login, type, saved: desktop.saved,
        });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--instructions')) {
        const { instructions } = await import('./instructions.mjs');
        await instructions({ name, page, state, until, press:button, saved:desktop.saved, shot:screen, profile:desktop.profile,
          raw:text=>page.keyboard.insertText(text), send:async prompt=>{ await type(prompt); await button('submit'); } });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--sync-recovery')) {
        const { recoverSettings } = await import('../src/administration/qa/recovery.mjs');
        await recoverSettings({ relay, press:button, until, state, shot:screen, type:text=>page.keyboard.insertText(text), page, name, saved:desktop.saved });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--administration')) {
        const { administration } = await import('../src/administration/qa/journey.mjs');
        await administration({ relay, press:button, until, state, shot:screen, raw:text=>page.keyboard.insertText(text), page, engine:name });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--storage=viewer')) {
        const { viewerStorage } = await import('../src/portability/storage.mjs');
        await viewerStorage({ name, relay, press: button, until, state, shot:screen, saved: desktop.saved });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--portability')) {
        const { viewerData } = await import('../src/portability/qa.mjs');
        await viewerData({ page, name, relay, press: button, until, state, shot: screen, saved: desktop.saved });
        assert.deepEqual(errors, []);
        continue;
      }
      if (desktop.balance) {
        const { runBalance } = await import('../src/workspace/balancing/qa/journey.mjs');
        await runBalance({ fixture:desktop.balance, press:button, until, state, shot:screen,
          saved:desktop.saved, type, page });
        assert.deepEqual(errors, []);
        continue;
      }
      if (desktop.project) {
        const { viewerProject } = await import('./repositories.mjs');
        await viewerProject({desktop, page, state, name, until, press:button, shot:screen, type});
        assert.deepEqual(errors, []);
        continue;
      }
      if (desktop.historyData) {
        const { viewerRevision } = await import('./revisions.mjs');
        await viewerRevision({ desktop, state, shot: screen, press: button, name, until, type });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--titles')) {
        const {titles}=await import('./titles.mjs');
        await titles({name, state, press:button, until, saved:desktop.saved, shot:screen,
          send:async prompt=>{ await type(prompt); await button('submit'); }});
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--about')) {
        const { changelog } = await import('../src/workspace/app_updates/qa.mjs');
        await changelog({ page, shot:screen, press:button, until });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--inventory')) {
        const { viewerInventory } = await import('../src/workspace/providers/qa.mjs');
        await viewerInventory({ name, state, press:button, shot:screen, until, saved:desktop.saved, page });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--fleet')) {
        const { manageFleet } = await import('../src/workspace/accounts/qa.mjs');
        await manageFleet({
          press: button, shot: screen, saved: desktop.saved, state, page, name, until,
          type: (text) => page.keyboard.insertText(text),
        });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--accounts')) {
        const { exerciseAccounts } = await import('./accounts.mjs');
        await exerciseAccounts({
          press: button, shot: screen, saved: desktop.saved, state, page, name, until,
          type: (text) => page.keyboard.insertText(text),
        });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--contexts')) {
        const { productContexts }=await import('./contexts.mjs');
        await productContexts({out,press:button,shot:screen,saved:desktop.saved,relay,
          state,page,until,type:text=>page.keyboard.insertText(text)});
        assert.deepEqual(errors,[]);
        continue;
      }
      if(process.argv.includes('--folders')){
        const {viewerProjects}=await import('../src/composition/header/journey.mjs');
        await viewerProjects({desktop,name,page,button,until,state,screen,type});
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--composition')) {
        const { viewerComposer } = await import('../src/composition/journey.mjs');
        await viewerComposer({ desktop, name, page, button, until, state, screen, type });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--large-diff')) {
        const { patches } = await import('./patches.mjs');
        await patches({press:button, until, shot:screen, state, saved:desktop.saved, page, name});
        assert.deepEqual(errors, []);
        continue;
      }
      if(process.argv.includes('--history')){
        const {history}=await import('./history.mjs');
        await history({press:button,until,shot:screen,state,saved:desktop.saved,page,name});
        assert.deepEqual(errors,[]);
        continue;
      }
      if(process.argv.includes('--screens')){
        const {screens}=await import('./screens.mjs');
        await screens({name,page,press:button,until,shot:screen,state});
        assert.deepEqual(errors,[]);
        continue;
      }
      if (desktop.sample) {
        const { reports } = await import(desktop.sample.receipts ? './receipts.mjs' : './reports.mjs');
        await reports({sample:desktop.sample, until, press:button, state, shot:screen, page, name});
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--prose')) {
        const chat = desktop.saved().chats[0];
        if (!ready.messages) {
          await button('open-nav');
          await button('open-' + chat.id);
        }
        const rendered = await until(
          (s) => s.outcome === 'complete' && s.controls['copy-code'],
          'Restored selectable Markdown',
        );
        assert(!rendered.controls['run-code']);
        await screen('prose');
        await page.evaluate(() => {
          window.copiedCode = [];
          Object.defineProperty(navigator, 'clipboard', {
            configurable: true,
            value: { writeText: async (text) => window.copiedCode.push(text) },
          });
        });
        await button('copy-code');
        await page.waitForFunction(() => window.copiedCode.length > 0);
        assert.deepEqual(await page.evaluate(() => window.copiedCode), [
          "$city = 'São Paulo'\nWrite-Output $city",
        ]);
        await screen('code-copied');
        assert.deepEqual(errors, []);
        console.log(name, 'persisted Markdown, Unicode code copy and console exclusion passed');
        continue;
      }
      if (process.argv.includes('--appearance-product')) {
        const { appearanceProduct } = await import('./appearance-product.mjs');
        await appearanceProduct({
          name, page, state, until, press: button, shot: screen, saved: desktop.saved,
          raw: text => page.keyboard.insertText(text),
        });
        assert.deepEqual(errors, []);
        continue;
      }
      if (desktop.drawer) {
        const { drawer } = await import('../src/workspace/sidebar/swipe.mjs');
        await drawer({
          ...desktop.drawer, name, page, until, button, state,
          shot: (stage) => screen('drawer-' + desktop.drawer.width + '-' + stage),
        });
        assert.deepEqual(errors, []);
        continue;
      }
      if (desktop.reading) {
        const { reading } = await import('../src/scroll/journey.mjs');
        await reading({
          fixture: desktop.reading, page, name, until, press: button, shot: screen, type,
          send: async (prompt) => { await type(prompt); await button('submit'); },
        });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--sidebar-keys')) {
        const { viewerKeys } = await import('../src/workspace/sidebar/keys.mjs');
        await viewerKeys({ relay, name, page, until, state, press: button, shot: screen, type });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--sidebar-groups')) {
        const { viewerGroups } = await import('../src/workspace/sidebar/groups.mjs');
        await viewerGroups({ desktop, page, button, until, screen, name });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--sidebar')) {
        const { viewerSidebar } = await import('../src/workspace/sidebar/journey.mjs');
        await viewerSidebar({ desktop, page, button, until, screen, state, name });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--navigation')) {
        const { viewerNavigation } = await import('./navigation.mjs');
        await viewerNavigation({ desktop, page, button, until, screen, ready, name });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--paired-limits')) {
        const { viewerLimits } = await import('./limits.mjs');
        await viewerLimits({ desktop, page, button, until, screen, ready, type, name });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--alerts')) {
        const { viewerAlerts } = await import('./notifications.mjs');
        await viewerAlerts({ desktop, page, button, until, screen, ready, name });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--account-credits')) {
        const { accountCredits } = await import('./account-credits.mjs');
        await accountCredits({ name, profile: desktop.profile, press: button, shot: screen, page,
          saved: desktop.saved, state, until });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--usage')) {
        const { viewerUsage } = await import('./usage.mjs');
        await viewerUsage({ page, until, button, screen, desktop, type });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--published-pages')) {
        const { relayArtifacts } = await import('./artifact-relay.mjs');
        await relayArtifacts({ name, page, state, until, shot: screen, press: button, relay, profile: desktop.profile });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--artifact-revisions')) {
        const { artifactRevisions } = await import('./artifact-revisions.mjs');
        await artifactRevisions({
          name, page, state, until, shot: screen, press: button, saved: desktop.saved,
          profile: desktop.profile, send: async text => { await type(text); await button('submit'); },
        });
        assert.deepEqual(errors, []);
        continue;
      }
      if (process.argv.includes('--paired-content')) {
        if (process.argv.includes('--frame-fonts')) {
          const { frameFonts } = await import('./frame-fonts.mjs');
          await frameFonts({ page, state, screen, until, button, type });
        } else await content({ page, state, screen, until, button, type });
        assert.deepEqual(errors, []);
        continue;
      }
      const prompt = 'From ' + name;
      await type(prompt);
      await button('submit');
      await until(
        (s) => !s.draft && s.messages === 2 && s.chats === ready.chats + 1,
        'Save remote prompt',
      );
      await until(
        (s) => s.messages === 2 && !s.saving && s.outcome === 'complete',
        'Complete remote turn',
        30000,
      );
      await screen('reply');
      await desktop.until(
        (s) => s.chats === ready.chats + 1 && !s.running && !s.saving,
        'Save on desktop',
      );
      const chat = desktop.saved().chats.find((c) => c.messages[0]?.blocks?.[0]?.text === prompt);
      assert.ok(chat);
      assert.equal(chat.messages[1].status, 'complete');
      assert(
        chat.messages[1].blocks.some((b) => b.type === 'markdown' && b.text === 'Codex answer'),
      );
      await desktop.press('open-' + chat.id);
      await desktop.until((s) => s.messages === 2 && s.outcome === 'complete', 'Show remote turn');
      await desktop.shot(name + '-on-desktop');
      await desktop.send('Back from desktop');
      await desktop.until(
        (s) => s.messages === 4 && !s.saving && s.outcome === 'complete',
        'Complete on desktop',
      );
      await until(
        (s) => s.messages === 4 && s.outcome === 'complete',
        'Receive completed desktop turn',
      );
      await screen('synced');
      const draft = 'Hold on ' + name;
      await type(draft);
      await desktop.until((s) => s.draft === draft.length, 'Desktop received phone draft', 18000);
      relay.offline = true;
      try {
        await page.reload();
        const blocked = await until(
          (s) => !s.ready && s.relay === 'Reconnecting',
          '503 response during session restore',
          30000,
        );
        assert.equal(blocked.chats, 0);
        assert(!blocked.controls.submit && !blocked.controls['open-nav']);
        await screen('recovering');
      } finally {
        relay.offline = false;
      }
      await until(
        (s) => s.ready && s.chats === ready.chats + 1 && s.available === 4,
        'Restore verified workspace automatically',
        35000,
      );
      if ((await state()).messages !== 4) {
        await button('open-nav');
        await button('open-' + chat.id);
      }
      await until(
        (s) => s.messages === 4 && s.draft === draft.length,
        'Hydrate selected chat and draft',
      );
      await screen('restored');
      await button('submit');
      await until(
        (s) => !s.draft && s.messages === 6 && s.outcome === 'complete',
        'Complete restored draft',
        30000,
      );
      await desktop.until(
        (s) => !s.draft && !s.saving && s.messages === 6 && s.outcome === 'complete',
        'No duplicate after reconnection',
        20000,
      );
      await images(chat);
      await forms(chat);
      await content({ page, state, screen, until, button, type });
      const peer = await ctx.newPage();
      await peer.goto(relay.origin + '/?qa=1');
      await peer.waitForFunction(() => window.studioFrame?.ready);
      await page.bringToFront();
      await button('open-nav');
      await until((s) => s.drawer, 'Phone navigation');
      await screen('drawer');
      await button('connections');
      await until((s) => s.page === 'Connections', 'Phone connections');
      await screen('connections');
      await button('relay-configure');
      await button('sign-out');
      const cleared = await until(
        (s) => !s.ready && s.relay === 'Disconnected' && s.controls.pair,
        'Sign out',
      );
      assert.equal(cleared.chats, 0);
      assert.equal(cleared.draft, 0);
      assert.equal(cleared.messages, 0);
      assert(!cleared.controls.submit && !cleared.panel);
      await peer.bringToFront();
      await peer.waitForFunction(
        () =>
          window.studioFrame?.relay === 'Disconnected' &&
          !window.studioFrame.ready &&
          !window.studioFrame.chats &&
          !window.studioFrame.draft,
      );
      await peer.close();
      await page.bringToFront();
      await page.reload();
      await until(
        (s) => !s.ready && s.relay === 'Disconnected' && s.controls.pair,
        'Remain signed out on reload',
      );
      assert.deepEqual(errors, []);
      console.log(name, 'passed paired GPUI');
    } catch (e) {
      await screen('failure').catch(() => {});
      const last = await state().catch(() => null);
      console.log(
        'Last frame',
        JSON.stringify({ ...last, controls: Object.keys(last?.controls || {}) }),
      );
      console.log('Fixture route counts', JSON.stringify(Object.fromEntries(relay.counts)));
      throw Error(scrub(e));
    } finally {
      await browser.close();
    }
  }
}
