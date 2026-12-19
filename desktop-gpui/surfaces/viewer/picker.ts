// The viewer lives in a sandbox. Its menu follows the app's ChoicePicker
// keyboard and focus behavior, with a popover above the clipped tool strip.
import { button, element, glyph } from './controls';

let nextId = 0;
export function picker(
  parent: HTMLElement,
  title: string,
  values: string[],
  index: number,
  change: (index: number) => void,
  signal: AbortSignal,
) {
  const trigger = button('', toggle);
  const text = element('span');
  const list = element('div', 'picker-list');
  list.id = 'choice-' + ++nextId;
  list.setAttribute('role', 'listbox');
  list.setAttribute('aria-label', title);
  list.hidden = true;
  list.dataset.ownKeys = '';
  trigger.className = 'picker-trigger';
  trigger.dataset.ownKeys = '';
  trigger.setAttribute('role', 'combobox');
  trigger.setAttribute('aria-label', title);
  trigger.setAttribute('aria-expanded', 'false');
  trigger.setAttribute('aria-controls', list.id);
  trigger.setAttribute('aria-haspopup', 'listbox');
  if (title === 'Lighting') trigger.append(glyph('sun'));
  trigger.append(text, glyph('down'));
  parent.append(trigger, list);
  const entries = values.map((value, at) => {
    const row = button(value, () => {
      choose(at);
      change(at);
      hide(true);
    });
    row.setAttribute('role', 'option');
    row.id = list.id + '-' + at;
    row.tabIndex = -1;
    list.append(row);
    return row;
  });
  function choose(at: number) {
    index = at;
    text.textContent = values[index];
    trigger.title = title + ' · ' + values[index];
    entries.forEach((node, i) => node.setAttribute('aria-selected', String(i === at)));
  }
  function hide(focus = false) {
    if (list.hidden) return;
    list.hidden = true;
    trigger.setAttribute('aria-expanded', 'false');
    if (focus) trigger.focus({ preventScroll: true });
  }
  function place() {
    if (list.hidden) return;
    const rect = trigger.getBoundingClientRect();
    const room = Math.max(rect.top, innerHeight - rect.bottom) - 12;
    list.style.maxHeight = Math.max(28, room) + 'px';
    const width = list.offsetWidth;
    const height = list.offsetHeight;
    list.style.left = Math.max(4, Math.min(innerWidth - width - 4, rect.right - width)) + 'px';
    list.style.top =
      (rect.bottom + height + 6 <= innerHeight
        ? rect.bottom + 4
        : Math.max(4, rect.top - height - 4)) + 'px';
  }
  function open(at: number) {
    list.hidden = false;
    trigger.setAttribute('aria-expanded', 'true');
    place();
    entries[at]?.focus({ preventScroll: true });
    entries[at]?.scrollIntoView({ block: 'nearest' });
  }
  function toggle() {
    if (list.hidden) open(index);
    else hide();
  }
  let buffer = '';
  let last = 0;
  const key = (event: KeyboardEvent) => {
    if (event.altKey || event.metaKey || event.ctrlKey) return;
    const active = entries.indexOf(document.activeElement as HTMLButtonElement);
    if (event.key === 'Tab') {
      hide(true);
      return;
    }
    if (event.key === 'Escape') {
      if (list.hidden) return;
      hide(true);
    } else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
      const delta = event.key === 'ArrowUp' ? -1 : 1;
      open(active < 0 ? index : (active + delta + values.length) % values.length);
    } else if (event.key === 'Home') open(0);
    else if (event.key === 'End') open(values.length - 1);
    else if (event.key.length === 1 && event.key !== ' ') {
      const now = performance.now();
      buffer = (now - last < 600 ? buffer : '') + event.key.toLowerCase();
      last = now;
      const at = values.findIndex((v) => v.toLowerCase().startsWith(buffer));
      if (at >= 0) open(at);
    } else return;
    event.preventDefault();
    event.stopPropagation();
  };
  trigger.onkeydown = key;
  list.onkeydown = key;
  const outside = (event: Event) => {
    if (
      !(event.target instanceof Node) ||
      list.contains(event.target) ||
      trigger.contains(event.target)
    )
      return;
    hide();
  };
  addEventListener('pointerdown', outside, { capture: true, signal });
  addEventListener('focusin', outside, { signal });
  addEventListener('blur', () => hide(), { signal });
  addEventListener('resize', place, { signal });
  choose(index);
  return { choose };
}
