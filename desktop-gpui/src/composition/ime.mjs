// Browser-side regression for an existing draft reopened after rotation.
// Execute in the isolated paired --drawer context. Capture copies in memory
// and dispatch a synthetic paste. Never read the system clipboard.
import assert from 'node:assert/strict';

export async function draftEdits({ page, name, until, expectDraft }) {
  const ime = '東京';
  const pasted = 'Lívia 👋🏽\n東京';
  const length = (text) => new TextEncoder().encode(text).length;
  await page.evaluate(() => {
    window.draftCopies = [];
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: async (value) => window.draftCopies.push(value) },
    });
  });
  const settled = async (value, stage) => {
    await until((s) => s.draft === length(value) && s.messages === 34, stage);
    await page.waitForFunction(
      (value) =>
        document.activeElement?.nodeName === 'TEXTAREA' && document.activeElement.value === value,
      value,
      { timeout: 4500 },
    );
  };
  const copied = async (value) => {
    await page.keyboard.press('Control+a');
    await until(
      (s) => s.composition.caret[0] === 0 && s.composition.caret[1] === length(value),
      'Select composed text',
    );
    const old = await page.evaluate(() => window.draftCopies.length);
    await page.keyboard.press('Control+c');
    await page.waitForFunction((i) => window.draftCopies.length > i, old, { timeout: 4500 });
    assert.equal(await page.evaluate(() => window.draftCopies.at(-1)), value);
  };
  await settled('', 'Clear both lines on re-entry');
  if (name === 'chromium') {
    const cdp = await page.context().newCDPSession(page);
    try {
      for (const text of ['とう', ime])
        await cdp.send('Input.imeSetComposition', {
          text,
          selectionStart: text.length,
          selectionEnd: text.length,
        });
      await cdp.send('Input.insertText', { text: ime });
    } finally {
      await cdp.detach();
    }
  } else {
    // WebKit has no CDP. Model the DOM sequence, including the intermediate
    // marked text and the deletion event emitted while an IME owns input.
    await page.evaluate((ime) => {
      const edit = document.activeElement;
      const composition = (name, data) =>
        edit.dispatchEvent(new CompositionEvent('composition' + name, { data, bubbles: true }));
      composition('start', '');
      for (const data of ['とう', ime]) {
        composition('update', data);
        edit.value = data;
        edit.setSelectionRange(data.length, data.length);
        edit.dispatchEvent(
          new InputEvent('input', {
            inputType: 'insertCompositionText',
            isComposing: true,
            bubbles: true,
            data,
          }),
        );
      }
      const allowed = edit.dispatchEvent(
        new InputEvent('beforeinput', {
          inputType: 'deleteContentBackward',
          isComposing: true,
          cancelable: true,
          bubbles: true,
        }),
      );
      if (!allowed) throw Error('Interrupted marked text');
      composition('end', ime);
    }, ime);
  }
  await settled(ime, 'Commit composed text once');
  await copied(ime);
  const captured = await page.evaluate((value) => {
    const transfer = new DataTransfer();
    transfer.setData('text/plain', value);
    const paste = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(paste, 'clipboardData', { value: transfer });
    return !document.activeElement.dispatchEvent(paste);
  }, pasted);
  assert(captured, 'Editor received paste');
  await settled(pasted, 'Replace the selection with pasted Unicode');
  await copied(pasted);
  await expectDraft(pasted);
  await page.keyboard.press('Delete');
  await settled('', 'Delete the pasted selection');
  await expectDraft('');
  console.log(
    name,
    name === 'chromium' ? 'CDP IME' : 'synthetic IME',
    'composition, Unicode paste, copy and draft removal passed',
  );
}
