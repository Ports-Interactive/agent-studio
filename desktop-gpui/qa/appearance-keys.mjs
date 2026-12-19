// Roving focus and exposure of the actual choice, independent of the mode's rendered palette.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';

export async function appearanceKeys(driver) {
  const { name, page, press, until, input, shot } = driver;
  const inspect = page ? null : driver.automation();
  const key = async (web, native) => (page ? page.keyboard.press(web) : input(native));
  const check = async (label, id, what) => {
    const s = await until((s) => s.controls[id] && what(s.appearance), name + ' selected ' + label);
    if (page) {
      await page.waitForFunction(
        (label) => {
          const el = document.activeElement;
          return (
            el?.getAttribute('role') === 'radio' &&
            el.getAttribute('aria-label') === label &&
            el.getAttribute('aria-checked') === 'true'
          );
        },
        label,
        { timeout: 5500 },
      );
    } else {
      await pause(125);
      const choices = inspect().controls.filter(
        (c) => c.name === label && c.role === 'ControlType.RadioButton',
      );
      assert(
        choices.some((c) => c.focused && c.focusable && c.visible && c.enabled),
        'UIA active radio ' + label + ' ' + JSON.stringify(choices),
      );
    }
    const inView = (s) => {
      const [x, y, w, h] = s.controls[id],
        [left, top, width, height] = s.controls['look-scroll'];
      return (
        w > 0 &&
        h > 0 &&
        x >= left - 1 &&
        x + w <= left + width + 1 &&
        y >= top - 1 &&
        y + h <= top + height + 1
      );
    };
    if (!inView(s)) await until(inView, name + ' keyboard reveals ' + label, 4000);
    console.log(name, 'focused and selected', label);
  };
  if (page) {
    await page
      .getByRole('radiogroup', { name: 'Theme', exact: true })
      .getByRole('radio', { name: 'Dark', exact: true })
      .focus();
  } else {
    inspect('activate');
    await press('look-Theme-0');
  }
  const dark = () => check('Dark', 'look-Theme-0', (a) => a.mode === 'dark');
  const graphite = () => check('Graphite', 'look-Dark theme-0', (a) => a.preset === 'graphite');
  const last = () =>
    check('Solarized Dark', 'look-Dark theme-12', (a) => a.preset === 'solarized-dark');
  await dark();
  await key('ArrowRight', 'right');
  await check('Light', 'look-Theme-1', (a) => a.mode === 'light' && a.preset === 'paper');
  await key('ArrowLeft', 'left');
  await dark();
  await key('Tab', 'tab');
  await graphite();
  await key('ArrowRight', 'right');
  await check('Black', 'look-Dark theme-1', (a) => a.preset === 'black');
  await key('End', 'end');
  await last();
  await shot('appearance-key-end');
  await key('ArrowDown', 'down');
  await graphite();
  await key('ArrowUp', 'up');
  await last();
  await key('Home', 'home');
  await graphite();
  await key('Shift+Tab', 'backtab');
  await dark();
  console.log(name, 'appearance keys passed');
}
