// Browser accessibility is exercised against an ordinary launch without a QA
// geometry channel. All sessions, keys and message contents are disposable.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { largeWorkspace, installation } from '../../tests/large-workspace.ts';
import { pwaFixture, testDevice } from '../relay-client/tests/fixture.mjs';
import { delayedPaste, hardwareEditing } from './hardware.mjs';
import { launch, phone } from './phone.mjs';
import { seedWorkflow } from './workflow-journey.mjs';

const { fleet, conversations } = largeWorkspace();
const sample = conversations.find((chat) => chat.title === 'Long performance chat');
assert.equal(sample.messages.length, 34);
const workspace = { fleet, conversations };
const keyName = 'Workspace key';
const searchName = 'Search conversations';

async function test(engine) {
  const browser = await launch(engine);
  const relay = await pwaFixture();
  const context = await browser.newContext({ ...phone, reducedMotion: 'reduce' });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message.replaceAll(relay.key, '[isolated]')));
  const name = engine.name();
  const cdp = engine === chromium ? await context.newCDPSession(page) : null;
  const role = (role, name) => page.getByRole(role, { name, exact: typeof name === 'string' });
  const button = (name) => role('button', name);
  const wait = async (control) => {
    await control.waitFor({ state: 'visible', timeout: 25000 });
    assert.equal(await control.count(), 1);
    assert(await control.isVisible());
  };
  const activate = async (control, key = 'Enter') => {
    await wait(control);
    if (key === 'click') await control.evaluate((el) => el.click());
    else await control.press(key);
  };
  const focusInput = async (name) => {
    const input = role('textbox', name);
    await wait(input);
    await input.focus();
    await page.waitForFunction(
      (name) =>
        document.activeElement?.tagName === 'TEXTAREA' &&
        document.activeElement.getAttribute('aria-label') === name,
      name,
    );
    assert.equal(await input.count(), 1, 'One named editable');
  };
  const focused = async (name) => {
    await page.waitForFunction(
      (label) => document.activeElement?.getAttribute('aria-label') === label,
      name,
      { timeout: 5500 },
    );
    const ax = await inspect();
    if (ax)
      assert(
        ax.some((item) => item.name === name && item.focused),
        'AX focus on ' + name,
      );
  };
  const inspect = async () => {
    const safe = await page.evaluate((secret) => {
      const tree = document.querySelector('#gpui-accessibility');
      const receiver = document.querySelector('textarea');
      return {
        semantics: !!tree && !tree.outerHTML.includes(secret),
        receiver: !!receiver && !receiver.value.includes(secret),
        document: !document.body.innerText.includes(secret),
        edit: !window.testPrivateEditExposed,
      };
    }, relay.key);
    for (const [area, protectedValue] of Object.entries(safe)) {
      assert(protectedValue, 'Private value must stay out of the browser ' + area);
    }
    if (!cdp) return null;
    const { nodes } = await cdp.send('Accessibility.getFullAXTree');
    assert(!JSON.stringify(nodes).includes(relay.key), 'No workspace key in the browser AX tree');
    return nodes
      .filter((node) => !node.ignored)
      .map((node) => ({
        role: node.role?.value,
        name: node.name?.value || '',
        disabled: node.properties?.some((p) => p.name === 'disabled' && p.value?.value === true),
        focused: node.properties?.some((p) => p.name === 'focused' && p.value?.value === true),
      }));
  };
  const signedOut = async () => {
    await wait(button('Sign in'));
    await wait(button('Install app'));
    await wait(role('heading', 'Sign in to your workspace'));
    await wait(role('textbox', keyName));
    assert.equal(await button('Open conversations').count(), 0);
    assert.equal(await role('log', 'Conversation').count(), 0);
    assert.equal(await button('Connections').count(), 0);
    assert.equal(await button('Sign in').getAttribute('aria-disabled'), 'true');
    const tree = await inspect();
    if (tree) {
      assert(tree.some((n) => n.role === 'button' && n.name === 'Sign in' && n.disabled));
      assert(tree.some((n) => n.role === 'textbox' && n.name === keyName));
      assert(!JSON.stringify(tree).includes(sample.title));
      assert(!JSON.stringify(tree).includes('saved history'));
    }
  };
  try {
    if (cdp) await cdp.send('Accessibility.enable');
    await testDevice(relay, installation.id).call('v1/state', { revision: 0, workspace }, 'PUT');
    const seeded = await seedWorkflow(relay);
    let received;
    page.on('response', (response) => {
      if (response.url().endsWith('/workflows/list') && response.ok()) {
        const reading = response.json().then(
          (manifest) => {
            const match = manifest.docs.some((doc) => doc.id === seeded.id);
            console.log(name, 'Workflow list', response.status(), manifest.docs.length, match);
            return match;
          },
          (error) => {
            const reason = ['evicted', 'No resource', 'body is unavailable', 'preflight', 'failed', 'closed']
              .find((word) => error.message.includes(word));
            console.log(name, 'Workflow response unavailable', error.name, reason ?? 'unknown');
            return false;
          },
        );
        received ??= reading;
      }
    });
    await page.goto(relay.origin);
    await signedOut();
    assert(!(await page.evaluate(() => window.studioFrame)), 'No QA hooks');
    await activate(button('Install app'));
    await wait(role('dialog', 'Install Agent Studio'));
    assert.equal(await button('Sign in').count(), 0, 'Login behind install dialog');
    assert.equal(await role('textbox', keyName).count(), 0);
    await focused('Close');
    await page.keyboard.press('Tab');
    await focused('Install Viewer');
    await page.keyboard.press('Shift+Tab');
    await focused('Close');
    await page.keyboard.press('Escape');
    await signedOut();
    await focused('Install app');
    await page.keyboard.press('Space');
    await wait(role('dialog', 'Install Agent Studio'));
    await activate(button('Close'), 'Space');
    await signedOut();
    console.log(name, 'signed-out labels and keyboard install sheet passed');

    await focusInput(keyName);
    await page.evaluate((secret) => {
      document.querySelector('textarea').addEventListener('input', (event) => {
        if (!event.isComposing && event.target.value.includes(secret))
          window.testPrivateEditExposed = true;
      });
    }, relay.key);
    await page.keyboard.insertText(relay.key);
    await page.waitForFunction(
      () =>
        document.querySelector('[aria-label="Sign in"]')?.getAttribute('aria-disabled') === null,
    );
    await inspect();
    await activate(button('Show workspace key'), 'click');
    await wait(button('Hide workspace key'));
    await focusInput(keyName);
    await inspect();
    await activate(button('Hide workspace key'), 'click');
    await wait(button('Show workspace key'));
    await inspect();
    await activate(button('Sign in'));
    const open = button('Open conversations');
    await wait(open);
    assert.equal(await role('textbox', keyName).count(), 0);
    assert.equal(await button('Sign in').count(), 0);
    await inspect();
    console.log(name, 'real paired login and masked/revealed key redaction passed');

    const menu = role('dialog', 'Conversations');
    await activate(open, 'click');
    await wait(menu);
    await wait(button('Close conversations'));
    assert.equal(await open.count(), 0, 'Underlying app is outside the modal scope');
    await button('Close conversations').focus();
    await pause(100);
    await page.keyboard.press('Tab');
    await page.waitForFunction(
      () =>
        document.activeElement?.closest('[role="dialog"]') &&
        document.activeElement.getAttribute('aria-label') !== 'Close conversations',
    );
    const drawer = await inspect();
    if (drawer) assert(drawer.some((n) => n.focused && n.name !== 'Close conversations'));
    await page.keyboard.press('Escape');
    await wait(open);
    assert.equal(await menu.count(), 0);
    await activate(open, 'Space');
    await wait(menu);
    await wait(role('tabpanel', 'Active conversations'));
    await focusInput(searchName);
    const searchText = async (value) =>
      page.waitForFunction(
        ([name, value]) =>
          document.activeElement?.getAttribute('aria-label') === name &&
          document.activeElement.value === value,
        [searchName, value],
      );
    await page.keyboard.insertText('ab');
    await searchText('ab');
    await page.keyboard.press('ArrowLeft');
    await page.keyboard.insertText('x');
    await searchText('axb');
    await hardwareEditing(page, searchText);
    console.log(name, 'hardware selection, cut, redo, undo and paste passed');
    // DOM focus changes synchronously. A screen reader can immediately
    // send the first arrow in the same task, before the next GPUI frame.
    await role('tab', 'Active').evaluate((element) => {
      element.focus();
      for (const type of ['keydown', 'keyup'])
        element.dispatchEvent(
          new KeyboardEvent(type, {
            key: 'ArrowRight', code: 'ArrowRight', bubbles: true, cancelable: true,
          }),
        );
    });
    await focused('History');
    await page.keyboard.press('Home');
    await focused('Active');
    await focusInput(searchName);
    await searchText('axb');
    await page.keyboard.press('Control+a');
    // "axb" can itself have no results. Establish a positive result before
    // replacing the query so the prior status cannot satisfy the new wait.
    await page.keyboard.insertText(sample.title);
    await searchText(sample.title);
    await wait(button(new RegExp('^' + sample.title + '(,|$)')));
    assert.equal(await role('status', 'No matches').count(), 0);
    await page.keyboard.press('Control+a');
    await page.keyboard.insertText('unmatched-question-79281');
    await searchText('unmatched-question-79281');
    await wait(role('status', 'No matches'));
    await page.evaluate(async () => {
      for (let i = 0; i < 5; i++) {
        await new Promise(requestAnimationFrame);
        const rows = document.querySelectorAll('[role="status"][aria-label="No matches"]');
        if (rows.length !== 1) throw Error('Lost the current empty result');
      }
    });
    const active = role('tab', 'Active');
    await active.focus();
    await focused('Active');
    await page.keyboard.press('ArrowRight');
    await focused('History');
    await wait(role('tabpanel', 'Conversation history'));
    await wait(role('status', 'No matches'));
    await page.keyboard.press('ArrowDown');
    await focused('Conversation history');
    await page.keyboard.press('Shift+Tab');
    await focused('History');
    await page.keyboard.press('Home');
    await focused('Active');
    await page.keyboard.press('Tab');
    await focused('Active conversations');
    await page.keyboard.press('Shift+Tab');
    await focused('Active');
    await page.keyboard.press('End');
    await focused('Screens');
    await wait(role('tabpanel', 'Screens'));
    await page.keyboard.press('Home');
    await focused('Active');
    await wait(role('tabpanel', 'Active conversations'));
    await activate(button('Clear search'), 'click');
    await focusInput(searchName);
    await page.keyboard.insertText(sample.title);
    // The unfiltered list can contain this same chat until the asynchronous
    // search finishes. Focus the final virtualized row, after filtering.
    await page.waitForFunction((name) => {
      const rows = document.querySelectorAll('[aria-label^="Move "][aria-label$=" to history"]');
      return (
        rows.length === 1 && rows[0].getAttribute('aria-label') === 'Move ' + name + ' to history'
      );
    }, sample.title);
    const chat = button(new RegExp('^' + sample.title + '(,|$)'));
    await wait(chat);
    await chat.focus();
    await page.waitForFunction(
      (name) => document.activeElement?.getAttribute('aria-label')?.startsWith(name),
      sample.title,
    );
    await page.waitForFunction(() => !document.querySelector('textarea').value);
    await page.keyboard.press('Shift+F10');
    await activate(role('menuitem', 'Delete conversation'));
    await wait(role('alertdialog', 'Delete conversation?'));
    assert.equal(await menu.count(), 0, 'Drawer covered by confirmation');
    await focused('Close');
    await page.keyboard.press('Shift+Tab');
    await focused('Delete');
    await page.keyboard.press('Tab');
    await focused('Close');
    await page.keyboard.press('Tab');
    await focused('Cancel');
    await page.keyboard.press('Escape');
    await wait(menu);
    assert.equal(await role('alertdialog', 'Delete conversation?').count(), 0);
    await activate(chat);
    await wait(role('log', 'Conversation'));
    await page.waitForFunction(() =>
      document.querySelector('#gpui-accessibility')?.textContent.includes('saved history'),
    );
    const send = button('Send message');
    await wait(send);
    assert.equal(await send.getAttribute('aria-disabled'), 'true', 'No message to submit');
    const transcript = await inspect();
    if (transcript) {
      assert(transcript.some((n) => n.role === 'log' && n.name === 'Conversation'));
      assert(transcript.some((n) => n.name === 'Send message' && n.disabled));
      assert(transcript.some((n) => n.role === 'StaticText' && n.name.includes('saved history')));
      assert(!transcript.some((n) => n.name.includes('Please update module 0.')));
    }
    console.log(name, 'drawer, keyboard traversal, search, visible transcript and Escape passed');

    // Opening an existing chat leaves its phone composer at rest.
    await activate(button('Write a message'));
    await activate(button('Templates'));
    await activate(button('New template'));
    await focusInput('Template name');
    await delayedPaste(page, focusInput);
    await page.keyboard.insertText('Keyboard fixture');
    await focusInput('Template text');
    await page.keyboard.insertText('Plan {{topic');
    const save = button('Save template');
    const checkSave = async (enabled) => {
      await wait(save);
      await page.waitForFunction(
        (enabled) => {
          const control = document.querySelector('#gpui-accessibility [aria-label="Save template"]');
          return !!control && (control.getAttribute('aria-disabled') !== 'true') === enabled;
        },
        enabled,
      );
      assert.equal(await save.isEnabled(), enabled);
      const ax = await inspect();
      if (ax)
        assert(
          ax.some((n) => n.name === 'Save template' && !n.disabled === enabled),
          'The template action exposes its current availability in Chromium AX',
        );
    };
    await checkSave(false);
    await page.keyboard.insertText('}}');
    await checkSave(true);
    await activate(button('Cancel'));
    await wait(button('New template'));
    await page.keyboard.press('Escape');
    await wait(open);
    console.log(name, 'an incomplete template disables Save until corrected');

    const create = button('New conversation');
    await wait(create);
    assert.equal(await create.getAttribute('aria-keyshortcuts'), 'Control+N Meta+N');
    await create.focus();
    await focused('New conversation');
    // Deliver Meta through the document so Windows cannot open a browser window.
    assert(await page.evaluate(() => {
      const event = new KeyboardEvent('keydown', {
        key: 'n', code: 'KeyN', metaKey: true, bubbles: true, cancelable: true,
      });
      return !document.activeElement.dispatchEvent(event);
    }));
    await page.waitForFunction(() =>
      !document.querySelector('#gpui-accessibility')?.textContent.includes('saved history'),
    );
    await wait(open);
    console.log(name, 'Command+N opened a new conversation');

    await activate(open, 'click');
    const workflows = async () => {
      await activate(role('tab', 'Workflow'));
      await wait(role('tabpanel', 'Workflows'));
      await wait(button('Travel checklist'));
    };
    // Do not delay the first Enter until a network response. A stale
    // GPUI focus update used to send that key to Close conversations.
    await workflows();
    assert(await received, 'Viewer received the seeded workflow before showing its row');
    for (let i = 0; i < 3; i++) {
      await activate(role('tab', /^Agent(,|$)/));
      await wait(button('New conversation'));
      await workflows();
    }
    await activate(button('Travel checklist'));
    const graph = role('group', 'Workflow');
    await wait(graph);
    await activate(button('Chat'));
    await wait(button('Close chat'));
    assert.equal(await graph.count(), 0, 'Phone chat covers the underlying workflow');
    assert.equal(await button('Chat').count(), 0);
    await activate(button('Close chat'));
    await wait(graph);
    await wait(button('Chat'));
    console.log(name, 'workflow graph retired and restored around its phone chat');

    await activate(open, 'click');
    await activate(button('Connections'));
    await activate(button('Sync settings'));
    await activate(button('Sign out'));
    await signedOut();
    await page.reload();
    await signedOut();
    assert.deepEqual(errors, []);
    console.log(name, 'sign-out removed workspace controls and text');
  } catch (error) {
    // Describe shape and focus only. Never print arbitrary labels or values.
    const report = await page
      .evaluate(() => {
        const root = document.querySelector('#gpui-accessibility');
        const focused = document.activeElement;
        const index = Array.from(root?.querySelectorAll('[role]') ?? []);
        return {
          nodes: index.length,
          role: focused?.getAttribute('role') || focused?.tagName,
          index: index.indexOf(focused),
          labels: index.filter((e) => e.hasAttribute('aria-label')).length,
          modals: index.filter((e) => e.hasAttribute('aria-modal')).length,
          drawer: !!root?.querySelector('[role="dialog"][aria-label="Conversations"]'),
          workflowTab: !!root?.querySelector('[role="tabpanel"][aria-label="Workflows"]'),
        };
      })
      .catch(() => null);
    console.log('AX', name, JSON.stringify(report), 'errors', errors.length);
    throw error;
  } finally {
    await context.close();
    await relay.close();
    await browser.close();
  }
}

for (const engine of [chromium, webkit]) {
  if (!process.env.STUDIO_TEST_WEB || process.env.STUDIO_TEST_WEB === engine.name()) {
    await test(engine);
  }
}
