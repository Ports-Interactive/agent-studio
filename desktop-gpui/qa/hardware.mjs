// Laptop and iPad-style keyboard events on an isolated browser context.
// Let the actual textarea, GPUI key dispatch and undo stack process them.
// Do not use the OS clipboard. Inject only the event a browser would send.
import assert from 'node:assert/strict';

export async function hardwareEditing(page, text) {
  await page.evaluate(() => {
    window.copied = [];
    window.reads = 0;
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        async writeText(text) {
          window.copied.push(text);
        },
        async read() {
          ++window.reads;
          return [];
        },
      },
    });
  });
  const stroke = async (key, flags = { metaKey: true }) =>
    page.evaluate(([key, flags]) => {
      const element = document.activeElement;
      if (element.tagName !== 'TEXTAREA') throw Error('Lost the search field');
      const options = {
        key, ...flags, bubbles: true, cancelable: true,
        code: key.length === 1 ? 'Key' + key.toUpperCase() : key,
      };
      const handled = !element.dispatchEvent(new KeyboardEvent('keydown', options));
      element.dispatchEvent(new KeyboardEvent('keyup', options));
      return handled;
    }, [key, flags]);
  const selection = (a, b) =>
    page.waitForFunction(
      ([start, end]) => {
        const field = document.activeElement;
        return field.selectionStart === start && field.selectionEnd === end;
      },
      [a, b],
      { timeout: 4500 },
    );
  const snapshot = async () => page.evaluate(() => window.copied);
  try {
    await text('axb');
    const commandA = await stroke('a');
    const controlV = await stroke('v', { ctrlKey: true });
    const commandV = await stroke('v');
    assert.deepEqual(
      { commandA, controlV, commandV, reads: await page.evaluate(() => window.reads) },
      { commandA: true, controlV: false, commandV: false, reads: 0 },
      'Select all via GPUI and leave paste to the browser without a permission prompt',
    );
    await selection(0, 3);
    assert(await stroke('c'));
    assert.deepEqual(await snapshot(), ['axb']);
    assert(await stroke('ArrowRight'));
    await selection(3, 3);
    assert(await stroke('ArrowLeft', { metaKey: true, shiftKey: true }));
    await selection(0, 3);
    assert(await stroke('x'));
    await text('');
    assert.deepEqual(await snapshot(), ['axb', 'axb']);
    assert(await stroke('z'));
    await text('axb');
    assert(await stroke('z', { metaKey: true, shiftKey: true }));
    await text('');

    const pasted = 'North Tōkyō 🚃';
    assert(await page.evaluate((value) => {
      const item = new DataTransfer();
      item.setData('text/plain', value);
      const event = new Event('paste', { bubbles: true, cancelable: true });
      Object.defineProperty(event, 'clipboardData', { value: item });
      return !document.activeElement.dispatchEvent(event);
    }, pasted));
    await text(pasted);
    await selection(pasted.length, pasted.length);
    assert(await stroke('ArrowLeft', { altKey: true }));
    await page.waitForFunction((len) => document.activeElement.selectionEnd < len, pasted.length);
    assert(await stroke('ArrowLeft'));
    await selection(0, 0);
    assert(await stroke('ArrowRight', { metaKey: true, shiftKey: true }));
    await selection(0, pasted.length);
    await page.keyboard.insertText('axb');
    await text('axb');
    assert.equal(await page.evaluate(() => window.reads), 0);
  } finally {
    await page.evaluate(() => {
      delete navigator.clipboard;
      delete window.copied;
      delete window.reads;
    });
  }
}

// A mixed clipboard item needs an asynchronous Blob read. Hold one while
// focus switches between two empty fields with the same caret position.
export async function delayedPaste(page, focusInput) {
  await page.evaluate(() => {
    const arrayBuffer = Blob.prototype.arrayBuffer;
    Blob.prototype.arrayBuffer = function () {
      if (this.type !== 'image/png') return arrayBuffer.call(this);
      Blob.prototype.arrayBuffer = arrayBuffer;
      return new Promise((resolve) => {
        window.releasePaste = () => resolve(arrayBuffer.call(this));
      });
    };
    const item = new DataTransfer();
    item.setData('text/plain', 'Must remain in the original field');
    item.items.add(new File(['fixture'], 'held.png', { type: 'image/png' }));
    const event = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(event, 'clipboardData', { value: item });
    if (document.activeElement.dispatchEvent(event)) throw Error('Unhandled paste');
  });
  await page.waitForFunction(() => typeof window.releasePaste === 'function', null, { timeout: 5000 });
  await focusInput('Template text');
  await page.evaluate(async () => {
    window.releasePaste();
    delete window.releasePaste;
    for (let i = 0; i < 4; i++) await new Promise(requestAnimationFrame);
  });
  assert.equal(await page.evaluate(() => document.activeElement.value), '');
  await focusInput('Template name');
  assert.equal(await page.evaluate(() => document.activeElement.value), '');
}
