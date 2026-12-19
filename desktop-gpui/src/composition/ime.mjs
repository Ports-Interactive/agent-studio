// Browser-side regression for an existing draft reopened after rotation.
// Execute in the isolated paired --drawer context. Capture copies in memory
// and dispatch a synthetic paste. Never read the system clipboard.
import assert from 'node:assert/strict';

// Read only the two known synthetic IME glyphs in a disposable page.
// Distinguish a missing OS font from a renderer that never asks Canvas.
async function checkFallback(page) {
  return page.evaluate(() => {
    let paint;
    if (typeof OffscreenCanvas === 'function') {
      try {
        paint = new OffscreenCanvas(64, 64).getContext('2d');
      } catch {}
    }
    const route = paint ? 'OffscreenCanvas' : 'detached canvas';
    if (!paint) {
      const canvas = document.createElement('canvas');
      canvas.width = canvas.height = 64;
      paint = canvas.getContext('2d');
    }
    if (!paint) throw Error('Canvas text unavailable');
    const mask = (text) => {
      paint.clearRect(0, 0, 64, 64);
      paint.font = '32px sans-serif';
      paint.fillText(text, 2, 44);
      return paint.getImageData(0, 0, 64, 64).data.join(',');
    };
    const host = new Set(['東', '京', '\u{10FFFF}'].map(mask)).size === 3;
    const proto = Object.getPrototypeOf(paint);
    const original = proto.fillText;
    const marked = new Set();
    proto.fillText = function (...args) {
      const out = Reflect.apply(original, this, args);
      if (args[0] === '東' || args[0] === '京') marked.add(args[0]);
      return out;
    };
    window.imeGlyphs = () => {
      proto.fillText = original;
      return marked.size;
    };
    return { host, route };
  });
}

export async function draftEdits({ page, name, until, expectDraft, shot }) {
  const cjk = await checkFallback(page);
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
  const pasteText = () =>
    page.evaluate((value) => {
      const transfer = new DataTransfer();
      transfer.setData('text/plain', value);
      const paste = new Event('paste', { bubbles: true, cancelable: true });
      Object.defineProperty(paste, 'clipboardData', { value: transfer });
      return !document.activeElement.dispatchEvent(paste);
    }, pasted);
  assert(await pasteText(), 'Editor received paste');
  await settled(pasted, 'Replace the selection with pasted Unicode');
  await shot('unicode');
  assert.equal(
    await page.evaluate(() => window.imeGlyphs()),
    2,
    'Request the two absent Japanese glyphs from the browser',
  );
  console.log(
    name,
    cjk.route,
    cjk.host ? 'distinct browser CJK glyph masks' : 'browser lacks distinct CJK glyphs',
  );
  await copied(pasted);
  await expectDraft(pasted);
  await page.keyboard.press('Delete');
  await settled('', 'Delete the pasted selection');
  await expectDraft('');
  // Keep the selection and Delete in one task so the deferred IME mirror
  // has not caught up. A nonempty textarea with its caret at the end cannot
  // emit input for deleteContentForward, even though GPUI selected the text.
  // WebKit keyboard.insertText splits a multiline string into physical
  // keystrokes. At this tablet width Enter sends the draft. Exercise paste
  // through the same browser event used by a real clipboard operation.
  assert(await pasteText(), 'Editor received a second paste');
  await settled(pasted, 'Repopulate the editor');
  await expectDraft(pasted);
  const quick = await page.evaluate(() => {
    const editor = document.activeElement;
    const before = [editor.selectionStart, editor.selectionEnd, editor.value.length];
    const selected = !editor.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'a',
        keyCode: 65,
        code: 'KeyA',
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    editor.dispatchEvent(
      new KeyboardEvent('keyup', {
        key: 'a',
        keyCode: 65,
        code: 'KeyA',
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    editor.dispatchEvent(
      new KeyboardEvent('keyup', {
        key: 'Control',
        keyCode: 17,
        code: 'ControlLeft',
        bubbles: true,
        cancelable: true,
      }),
    );
    const pending = [editor.selectionStart, editor.selectionEnd];
    const removed = !editor.dispatchEvent(
      new InputEvent('beforeinput', {
        inputType: 'deleteContentForward',
        bubbles: true,
        cancelable: true,
      }),
    );
    return { before, selected, pending, removed };
  });
  assert.deepEqual(quick.before, [pasted.length, pasted.length, pasted.length]);
  assert.deepEqual(quick.pending, quick.before.slice(0, 2));
  assert(quick.selected, 'App selected the complete draft before mirror sync');
  assert(quick.removed, 'Handle deletion against a nonempty stale IME mirror');
  await settled('', 'Delete selection before mirror sync');
  await expectDraft('');
  console.log(
    name,
    name === 'chromium' ? 'CDP IME' : 'synthetic IME',
    'composition, Unicode paste, copy and draft removal passed',
  );
}
