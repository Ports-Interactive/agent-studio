// Drive the product through the hidden Windows desktop and paired mobile browsers.
// No direct mutation of the workspace. All input and expected replies are synthetic.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';

const body = 'From {{origin}} to {{destination}} and back to {{origin}} via {{constructor}}.';
const filled = 'From Oslo to Tokyo and back to Oslo via Paris.';
const prompt = 'Itinerary\n\n' + filled;
const savedText = (m) =>
  m.blocks
    .filter((b) => b.type === 'markdown')
    .map((b) => b.text)
    .join('');

async function choices({ press, until, key, shot, type }) {
  const at = await until(
    (s) => s.models > 1 && Number.isInteger(s.composition.modelIndex),
    'Read the fixture model catalog',
  );
  const first = at.composition.modelIndex;
  assert(first < at.models - 1, 'The first catalog page is active');
  await press('plan-mode');
  await until((s) => s.controls['mode-build'] && s.controls['mode-plan'], 'Choose a mode');
  await shot('compose-mode');
  await press('mode-plan');
  await until((s) => s.plan && !s.controls['mode-plan'], 'Choose Plan');
  await key('enter');
  await until((s) => s.controls['mode-build'], 'Reopen Mode from the keyboard');
  await key('home');
  await key('enter');
  await until((s) => !s.plan && !s.controls['mode-build'], 'Restore Build');
  await press('model');
  await until(
    (s) => s.controls['model-item-0'] && s.controls['model-item-' + (s.models - 1)],
    'Choose a model',
  );
  await shot('compose-model');
  await key('end');
  await key('enter');
  await until(
    (s) =>
      s.composition.modelIndex === s.models - 1 &&
      !s.controls['model-item-0'] &&
      !s.controls['fast-mode'],
    'Choose the second catalog page',
  );
  await press('composer-text');
  await type('/model');
  await until((s) => s.composition.picker, 'Load /model');
  await key('enter');
  await until(
    (s) => !s.draft && !s.composition.picker && s.controls['model-item-' + first],
    'Slash command opens the model list',
  );
  await press('model-item-' + first);
  await until(
    (s) =>
      s.controls['fast-mode'] && !s.controls['model-item-0'] && s.composition.modelIndex === first,
    'Restore original model and Fast',
  );
}

async function slider({ press, until, key, shot }) {
  await press('effort');
  const scale = await until((s) => s.panel && s.controls['effort-track'], 'Reasoning choices');
  await shot('compose-reasoning');
  assert.equal(scale.composition.levels, 5);
  await key('end');
  await until((s) => s.composition.level === 'high', 'End stops before Persistent');
  await key('right');
  await until((s) => s.composition.level === 'persistent', 'Deliberate Persistent');
  await key('escape');
  await until((s) => !s.panel, 'Escape closes Reasoning');
  await key('enter');
  await until((s) => s.panel && s.controls['level-2'], 'Keyboard reopens the focused trigger');
  await press('level-2');
  await until((s) => s.composition.level === 'medium', 'Pointer selects Medium');
  await key('escape');
  await until((s) => !s.panel, 'Return to composer');
}
async function templates({ press, until, raw, shot, type }) {
  await type('Itinerary');
  await press('templates');
  await press('template-new');
  await press('template-name');
  await raw('Round trip');
  await press('template-body');
  await raw(body);
  await shot('compose-template-edit');
  await press('template-save');
  await until(
    (s) => s.composition.templates === 1 && !s.saving && s.controls['template-use-0'],
    'Save an input template',
  );
  await shot('compose-template-list');
  await press('template-use-0');
  await until((s) => s.controls['template-field-2'], 'Repeated inputs share a field');
  await press('template-insert');
  await until((s) => s.panel && s.draft === 9, 'Incomplete input keeps the template open');
  for (const [i, value] of ['Oslo', 'Tokyo', 'Paris'].entries()) {
    await press('template-field-' + i);
    await raw(value);
  }
  await shot('compose-template-fill');
  await press('template-insert');
  await until((s) => !s.panel && s.draft === prompt.length && !s.messages, 'Append to unsent text');
  await shot('compose-template-result');
  await press('submit');
  await until((s) => !s.draft && !s.saving && s.outcome === 'complete', 'Send composed message');
}

async function nativeCommands({ check, state, type, press, shot, send, saved, key }) {
  const write = async (s) => {
    await press('composer-text');
    await type(s);
  };
  const reply = async (n) =>
    check(
      (s) => !s.draft && !s.running && !s.saving && s.messages === n && s.outcome === 'complete',
      'Complete turn ' + n,
      16000,
    );
  await write('/rea');
  await check((s) => s.composition.picker && !s.composition.loading, 'Load command list');
  await shot('compose-commands');
  await key('tab');
  await check(
    (s) => !s.composition.picker && s.panel && s.controls['effort-track'] && !s.draft,
    'Slash command opens Reasoning',
  );
  await key('escape');
  await check((s) => !s.panel, 'Dismiss Reasoning');
  await write('/map-r');
  await check((s) => s.composition.picker && s.composition.choices === 1, 'Load enabled skills');
  await shot('compose-skills');
  await key('enter');
  await check(
    (s) => !s.composition.picker && s.draft === '/map-route '.length,
    'Complete skill without sending',
  );
  await type('Use @May');
  await check((s) => s.composition.picker, 'Open file list');
  await check((s) => s.composition.matches === 1, 'Only safe matching files');
  await shot('compose-files');
  await key('tab');
  await check((s) => s.composition.mention === 1 && !s.composition.picker, 'Select file mention');
  await type('in $tra');
  await check((s) => s.composition.picker, 'Open app list');
  await check((s) => s.composition.matches === 1, 'Only enabled apps');
  await shot('compose-apps');
  await key('enter');
  await check((s) => s.composition.mention === 2 && !s.composition.picker, 'Select app mention');
  const text = '/map-route Use @"routes/May trip.md" in $travel-maps';
  assert.equal(state().draft, text.length + 1);
  await shot('compose-confirmed');
  await press('submit');
  await reply(4);
  const command = saved().chats[0].messages[2];
  assert.equal(savedText(command), text);
  assert.equal(command.skills[0].name, 'map-route');
  assert.deepEqual(
    command.mentions.map((entry) => entry.token),
    ['@"routes/May trip.md"', '$travel-maps'],
  );
  await send('/goal Chart the journey');
  await check(
    (s) => s.messages === 6 && s.outcome === 'complete' && !s.saving && s.controls['goal-clear'],
    'Persist Codex goal',
  );
  assert.equal(saved().chats[0].messages.at(-1).goal.status, 'complete');
  await shot('compose-goal');
  await write('Keep this');
  await press('goal-clear');
  await check(
    (s) =>
      s.messages === 8 &&
      !s.controls['goal-clear'] &&
      s.outcome === 'complete' &&
      s.draft === 9 &&
      !s.saving,
    'Clear goal preserving unsent text',
  );
  await press('submit');
  await reply(10);
  await send('/review');
  await reply(12);
  assert.match(JSON.stringify(saved().chats[0].messages.at(-1).blocks), /All routes checked/);
  await shot('compose-review');
  await write('/new Carry over');
  await press('submit');
  await check(
    (s) => s.composition.scratch && s.draft === 10 && !s.messages,
    'Carry text into a new chat',
  );
  // This is a second intentional use of the same submit button. Rapid
  // double clicks on it are ignored, including a double click on /new.
  await shot('compose-carried');
  await pause(250);
  await press('submit');
  await reply(2);
  assert(saved().chats.some((c) => savedText(c.messages[0]) === 'Carry over'));
}

async function nativeDelivery({ check, send, saved, key, type, press, shot }) {
  await send('[hold]');
  await check((s) => s.running === 1 && s.composition.stop && !s.saving, 'Turn held');
  await press('composer-text');
  await type('Queued prompt');
  await press('submit');
  await check((s) => s.queue === 1 && !s.saving && !s.draft, 'Queue after running turn');
  await press('composer-text');
  await type('A draft');
  await press(/^unqueue-/);
  await check(
    (s) => !s.queue && s.draft === 'Queued prompt\n\nA draft'.length,
    'Prepend queue to current draft',
  );
  await shot('compose-queue-return');
  await press('steer');
  await check((s) => s.outcome === 'complete' && !s.running && !s.saving && !s.draft, 'Steered');
  assert(saved().chats.some((c) => c.messages.at(-1)?.steering?.length === 1));
  await send('[failure]');
  await check(
    (s) => s.outcome === 'error' && !s.running && !s.saving && s.controls['retry-reply'],
    'Preserve retryable failure',
  );
  const target = () => saved().chats.find((c) => savedText(c.messages.at(-2)) === '[failure]');
  const replaced = () => {
    // A frame can be published immediately before a save changes a file
    // generation. Read the workspace's next consistent snapshot in that case.
    try {
      const final = target()?.messages.at(-1);
      return final?.status === 'error' && final.id !== attempt;
    } catch (error) {
      if (error.code === 'ENOENT') return false;
      throw error;
    }
  };
  const attempt = target().messages.at(-1).id;
  await press('composer-text');
  await type('Preserve');
  await press('retry-reply');
  await check(
    (s) => !s.running && !s.saving && s.outcome === 'error' && s.draft === 8 && replaced(),
    'Retry preserves draft',
  );
  await shot('compose-retried');
  await press('submit');
  await check((s) => s.outcome === 'complete' && !s.draft && !s.saving, 'Recovery');
  await send('[hold]');
  await check((s) => s.running === 1 && s.composition.stop && !s.saving, 'Hold for stop');
  await press('composer-text');
  await type('Later');
  await press('submit');
  await check((s) => s.queue === 1 && !s.saving && s.composition.stop, 'Pending stop');
  await press('submit');
  await pause(620);
  await check((s) => s.running === 1 && s.queue === 1, 'Double-click protection');
  await press('submit');
  // A held message from this very device comes back automatically to
  // the selected composer. It never starts itself after cancellation.
  await check(
    (s) => !s.running && !s.queue && s.draft === 5 && !s.saving && s.outcome === 'cancelled',
    'Cancellation restores this device’s held prompt',
  );
  await shot('compose-held');
  await pause(300);
  await press('submit');
  await check(
    (s) => s.outcome === 'complete' && !s.saving && !s.queue && !s.draft,
    'Send held message explicitly',
  );
  assert(saved().chats.some((c) => savedText(c.messages.at(-2)) === 'Later'));
}

export async function nativeImageDraft({ until, state, press, type, input, shot }) {
  const scratch = /^open-[0-9a-f-]{36}$/i;
  const ids = () => Object.keys(state().controls).filter((k) => scratch.test(k));
  await until(
    (s) =>
      s.attachments === 1 &&
      s.composition.scratches === 1 &&
      Object.keys(s.controls).some((k) => scratch.test(k)),
    'Image-only draft row',
  );
  const image = ids()[0];
  await press('composer-text');
  await type('A');
  await until(
    (s) => s.draft === 1 && s.attachments && s.composition.scratches === 1 && ids()[0] === image,
    'Adding text keeps the image draft in place',
  );
  input('backspace');
  await until(
    (s) =>
      !s.draft &&
      s.attachments &&
      s.composition.scratches === 1 &&
      ids().length === 1 &&
      ids()[0] === image,
    'Removing the last character restores the image-only title',
  );
  input('new');
  await until(
    (s) => !s.attachments && !s.draft && s.composition.scratch && s.controls[image],
    'Separate scratch',
  );
  await press('plan-mode');
  await until((s) => s.controls['mode-plan'], 'Open Mode');
  await press('mode-plan');
  await until((s) => s.plan, 'Select Plan for the second scratch');
  await press('composer-text');
  await type('Unsaved note');
  await until(
    (s) => !s.saving && s.composition.scratches === 2 && ids().length === 2,
    'Two separate scratches',
  );
  await shot('compose-scratches');
  const draft = ids().find((id) => id !== image);
  await press(image);
  await until((s) => s.attachments === 1 && !s.draft && !s.plan, 'Switch back to unsent image');
  await press(draft);
  await until(
    (s) => !s.attachments && s.draft === 12 && s.plan,
    'Recover second scratch and its settings',
  );
  for (const button of ['cancel', 'confirm']) {
    await press(draft.replace('open-', 'actions-'));
    await press('discard');
    await until((s) => s.controls.confirm && s.controls.cancel, 'Confirm draft discard');
    await shot('compose-discard-' + button);
    await press(button);
    await until(
      (s) => !s.panel && s.plan && s.draft === (button === 'cancel' ? 12 : 0),
      'Discard only on confirmation; preserve folder settings',
    );
  }
  await until(
    (s) => s.composition.scratches === 1 && !s.controls[draft] && s.controls[image],
    'Only image draft remains',
  );
  await press(image);
  await until(
    (s) => s.attachments === 1 && s.pictures === 1 && !s.draft && !s.plan,
    'Recover original image in Build mode',
  );
}

export async function nativeComposer({ until, press, type, raw, state, input, shot, saved, send }) {
  const check = async (fn, name, ms = 9500) => {
    await until(fn, name, ms);
    return state();
  };
  const key = async (k) => input(k);
  await choices({ until: check, press, key, shot, type });
  await slider({ until: check, press, key, shot });
  await templates({
    until: check,
    press,
    raw,
    shot,
    type: async (s) => {
      await press('composer-text');
      await type(s);
    },
  });
  assert.equal(saved().meta.inputTemplates[0].body, body);
  assert.equal(savedText(saved().chats[0].messages[0]), prompt);
  const journey = { check, state, type, press, shot, send, saved, key };
  await nativeCommands(journey);
  await nativeDelivery(journey);
}
export async function viewerComposer({ desktop, name, page, button, until, state, screen, type }) {
  const key = async (k) =>
    page.keyboard.press(
      { home: 'Home', end: 'End', right: 'ArrowRight', escape: 'Escape', enter: 'Enter' }[k],
    );
  const raw = async (text) => page.keyboard.insertText(text);
  const open = async () => {
    if ((await state()).controls.expand) await button('expand');
    await until((s) => s.controls['composer-text'], 'Expanded composer');
  };
  const row = async () => {
    const s = await until(
      (s) => s.controls['plan-mode'] && s.controls['fast-mode'] && s.controls.effort,
      'Mobile model controls',
    );
    const ids = [
      'plan-mode',
      'fast-mode',
      'attach-image',
      'templates',
      'model',
      'effort',
      'submit',
    ];
    const [_, y, , h] = s.controls.submit;
    for (const id of ids) {
      const [left, top, width, height] = s.controls[id];
      assert.ok(Math.abs(top + height / 2 - y - h / 2) < 1, id + ' should fit one row');
      assert.ok(left >= 0 && left + width <= s.width && width >= 26, id + ' is tappable');
    }
  };
  await button('mobile-new');
  await until(
    (s) => !s.messages && !s.draft && s.composition.scratch && s.models > 0,
    'Blank phone chat',
  );
  await row();
  await choices({ until, press: button, key, shot: screen, type: raw });
  await slider({ until, press: button, key, shot: screen });
  await row();
  const prefix = 'Plan from ' + name;
  await type(prefix);
  await key('enter');
  await raw('Second line');
  await until(
    (s) => s.draft === prefix.length + 12 && !s.messages,
    'Phone Enter inserts a line break',
  );
  await screen('compose-draft');
  await button('submit');
  await until(
    (s) => s.messages === 2 && s.outcome === 'complete' && !s.saving,
    'Reply from remote desktop',
    30000,
  );
  await page.touchscreen.tap(200, 190);
  await until((s) => s.controls.expand, 'Rest the editor outside the draft');
  await screen('compose-rest');
  const rest = await state();
  const [, editorTop, , editorHeight] = rest.controls['composer-area'];
  const [left, top, width, height] = rest.controls['usage-strip'];
  assert(Math.abs(left - 12) < 1 && Math.abs(left + width + 12 - rest.width) < 1, '12px phone insets');
  assert(Math.abs(top + height - rest.height) < 1, 'Usage touch target reaches the bottom edge');
  assert.equal(top + height, editorTop + editorHeight, 'No gap below the resting meter');
  assert(height >= 25, 'The resting chip includes its bottom touch area');
  await page.touchscreen.tap(rest.width / 2, rest.height - 2);
  await until((s) => s.panel && s.controls['refresh-usage'], 'Open usage at the bottom edge');
  await button('close-panel');
  await until((s) => !s.panel && s.controls.expand, 'Closing the meter retains the resting editor');
  await open();
  await row();
  await type('/map-r');
  await until(
    (s) => s.composition.picker && s.composition.choices === 1,
    'Read enabled skill catalog from desktop',
    25000,
  );
  await screen('compose-skills');
  await page.keyboard.press('Tab');
  await until(
    (s) => !s.composition.picker && s.draft === '/map-route '.length,
    'Complete remote skill',
  );
  await raw('Trip @May');
  await until((s) => s.composition.picker, 'Look up a remote file');
  await until((s) => s.composition.matches === 1, 'A remote file is available', 25000);
  await screen('compose-mention');
  await page.keyboard.press('Tab');
  await until((s) => s.composition.mention === 1, 'Remote file selected');
  await button('submit');
  await until(
    (s) => s.messages === 4 && s.outcome === 'complete' && !s.saving,
    'Send selected file and skill',
    30000,
  );
  await desktop.until(
    (s) =>
      !s.running &&
      !s.saving &&
      desktop
        .saved()
        .chats.some(
          (c) => c.messages.length === 4 && savedText(c.messages[0]) === prefix + '\nSecond line',
        ),
    'Persist phone messages',
  );
  const chat = desktop
    .saved()
    .chats.find((c) => savedText(c.messages[0]) === prefix + '\nSecond line');
  assert.equal(chat.messages[2].mentions[0].token, '@"routes/May trip.md"');
  assert.equal(chat.messages[2].skills[0].name, 'map-route');
  await open();
  const count = (await state()).composition.templates;
  await button('templates');
  await button('template-new');
  await button('template-name');
  await raw('Trip ' + name);
  await button('template-body');
  await raw('Today in {{city}}');
  await screen('compose-template-edit');
  await button('template-save');
  await until(
    (s) =>
      s.composition.templates === count + 1 && !s.saving && s.controls['template-use-' + count],
    'Save template to paired workspace',
  );
  await button('template-use-' + count);
  await button('template-field-0');
  await raw('Venice');
  await screen('compose-template-fill');
  await button('template-insert');
  await until(
    (s) => !s.panel && s.draft === 'Today in Venice'.length && !s.running,
    'Insert without sending',
  );
  await page.touchscreen.tap(200, 190);
  await until((s) => s.controls.expand, 'Rest with an unsent draft');
  await screen('compose-rest-draft');
  await button('submit');
  await until(
    (s) => s.messages === 6 && s.outcome === 'complete' && !s.draft && !s.saving,
    'Send from collapsed editor',
    30000,
  );
  await open();
  await button('templates');
  await button('template-delete-' + count);
  await button('template-no');
  await until(
    (s) => s.composition.templates === count + 1 && !s.controls['template-no'],
    'Cancel deletion',
  );
  await button('template-delete-' + count);
  await button('template-yes');
  await until(
    (s) => s.composition.templates === count && !s.saving && !s.controls['template-yes'],
    'Delete template',
  );
  await button('close-panel');
  await until((s) => !s.panel, 'Return to chat');
  await desktop.until(
    (s) =>
      s.composition?.templates === count &&
      !s.saving &&
      desktop.saved().chats.some((c) => c.id === chat.id && c.messages.length === 6),
    'Template delete reached desktop',
  );
  assert.equal(
    savedText(desktop.saved().chats.find((c) => c.id === chat.id).messages[4]),
    'Today in Venice',
  );
}
