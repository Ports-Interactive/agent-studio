import type { SentFile } from '../../../src/lib/sent-files';
import type { PaneSync, SyncedPane } from '../../../src/lib/comparison';
import type { Lighting } from '../../../src/lib/model-scene';

export type API = {
  ask(call: Record<string, unknown>): Promise<unknown>;
  emit(event: Record<string, unknown>): void;
  loadModel(): Promise<void>;
  stream?: string;
};
export type FileBrowser = {
  visible(show: boolean): void;
  present(inline: boolean, sequence?: [number, number]): void;
  pause(): void;
  light(mode: Lighting): void;
  destroy(): void;
};
export type Mount = {
  api: API;
  slot: number;
  file: SentFile;
  stage: HTMLElement;
  controls: HTMLElement;
  signal: AbortSignal;
  sync: PaneSync;
  comparison: boolean;
  inline(): boolean;
  select(delta: number): void;
  retry(): void;
  visible(): boolean;
  register(control: SyncedPane): void;
  onVisibility(update: (shown: boolean) => void): void;
  modelState(update: Model): void;
  lighting(): Lighting;
};
export type Model = {
  animated: boolean;
  playing: boolean;
  play(value: boolean): void;
  light(value: Lighting): void;
};
export function element<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = '',
  content = '',
) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (content) node.textContent = content;
  return node;
}
export function button(label: string, click: () => void) {
  const node = element('button', '', label);
  node.type = 'button';
  node.onclick = click;
  return node;
}

// A single path per control keeps all icon-only buttons keyboard and screen
// reader accessible without depending on a Svelte runtime inside the sandbox.
const paths = {
  down: 'm6 9 6 6 6-6',
  sun: 'M12 2v2 M12 20v2 M2 12h2 M20 12h2 M4.9 4.9l1.4 1.4 M17.7 17.7l1.4 1.4 M4.9 19.1l1.4-1.4 M17.7 6.3l1.4-1.4 M16 12a4 4 0 1 1-8 0a4 4 0 1 1 8 0Z',
  expand: 'M15 3h6v6 M21 3l-7 7 M3 15v6h6 M3 21l7-7',
  free: 'M9 7H7a5 5 0 0 0 0 10h2 M15 7h2a5 5 0 0 1 0 10h-2',
  linked: 'M9 7H7a5 5 0 0 0 0 10h2 M15 7h2a5 5 0 0 1 0 10h-2 M8 12h8',
  wave: 'M2 10v4m4-9v14m4-17v20m4-14v8m4-12v16m4-10v4',
  next: 'm9 6 6 6-6 6',
  back: 'm15 6-6 6 6 6',
  plus: 'M11 7v8m-4-4h8m4.5 0a8.5 8.5 0 1 1-17 0 8.5 8.5 0 1 1 17 0Zm-2.5 6 5 5',
  minus: 'M7 11h8m4.5 0a8.5 8.5 0 1 1-17 0 8.5 8.5 0 1 1 17 0Zm-2.5 6 5 5',
  fit: 'M4 14h6v6m0-6-7 7m17-11h-6V4m0 6 7-7M4 10h6V4m0 6L3 3m17 11h-6v6m0-6 7 7',
  reset: 'M3 5v6h6m-6 0a9 9 0 1 1 1.6 6',
  pause: 'M6 4h4v16H6ZM14 4h4v16h-4Z',
  play: 'M6 4 20 12 6 20Z',
  mute: 'M3 9h4l5-5v16l-5-5H3ZM16 9l6 6m0-6-6 6',
  sound: 'M3 9h4l5-5v16l-5-5H3ZM16 8q4 4 0 8m3-11q7 7 0 14',
  close: 'M6 6l12 12m0-12L6 18',
};
export function labelIcon(node: HTMLButtonElement, name: keyof typeof paths, label: string) {
  node.title = label;
  node.setAttribute('aria-label', label);
  node.className = 'icon';
  node.replaceChildren(glyph(name));
}
export function glyph(name:keyof typeof paths) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS(svg.namespaceURI, 'path');
  path.setAttribute('d', paths[name]);
  svg.append(path);
  svg.setAttribute("aria-hidden","true");
  return svg;
}
export function icon(name: keyof typeof paths, label: string, click: () => void) {
  const node = button('', click);
  labelIcon(node, name, label);
  return node;
}
export function ownKeys(element: HTMLElement) {
  element.dataset.ownKeys = '';
  element.tabIndex = 0;
}

export function failure(mount: Mount, cause: unknown) {
  if (mount.signal.aborted) return;
  const message = cause instanceof Error ? cause.message : 'Could not open this file.';
  const notice = element('div', 'notice');
  notice.setAttribute('role', 'alert');
  notice.append(element('span', '', message), button('Retry', mount.retry));
  mount.stage.replaceChildren(notice);
}

export function options(
  parent: HTMLElement,
  title: string,
  values: string[],
  selected: number,
  choose: (i: number) => void,
) {
  const group = element('div', 'choices');
  group.setAttribute('role', 'radiogroup');
  group.setAttribute('aria-label', title);
  function active(index: number) {
    nodes.forEach((item, i) => {
      item.tabIndex = i === index ? 0 : -1;
      item.setAttribute('aria-checked', String(i === index));
    });
    selected = index;
  }
  const nodes = values.map((value, index) => {
    const option = button(value, () => {
      active(index);
      choose(index);
    });
    if(title==='Views') option.prepend(glyph(index?'linked':'free'));
    option.setAttribute('role', 'radio');
    option.onkeydown = (event) => {
      const delta = { ArrowLeft: -1, ArrowUp: -1, ArrowDown: 1, ArrowRight: 1 }[event.key];
      if (!delta) return;
      event.preventDefault();
      const next = nodes[(selected + delta + nodes.length) % nodes.length];
      next.focus();
      next.click();
    };
    return option;
  });
  active(selected);
  group.append(...nodes);
  parent.append(group);
  return Object.assign(group,{ choose: active });
}
