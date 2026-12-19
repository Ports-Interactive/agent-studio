import {
  comparisonDetail,
  comparisonName,
  PaneSync,
  viewerColumns,
  type SyncedPane,
} from '../../../src/lib/comparison';
import { codeBlockAction, performCodeBlockAction } from '../../../src/lib/code-blocks';
import { renderMarkdown } from '../../../src/lib/markdown';
import { fileKind, paneLabel, type SentFiles } from '../../../src/lib/sent-files';
import { documentTextSchema, formatBytes } from '../../../src/lib/tool-output';
import type { Lighting } from '../../../src/lib/model-scene';
import {
  element,
  failure,
  icon,
  labelIcon,
  options,
  ownKeys,
  type API,
  type FileBrowser,
  type Model,
  type Mount,
} from './controls';
import { picture } from './image';
import { media } from './media';
import { model } from './model-pane';
import { table } from './table';

export type { API, FileBrowser };

async function markdown(mount: Mount) {
  const data = documentTextSchema.parse(
    await mount.api.ask({ method: 'document', slot: mount.slot }),
  );
  if (mount.signal.aborted) return;
  const body = element('article', 'document');
  ownKeys(body);
  // Same Marked + DOMPurify path as a 1.x reply. Suppress navigation and
  // submission of any link except a separately validated external action.
  body.innerHTML = renderMarkdown(data.text);
  if (!mount.api.stream) body.querySelectorAll('.code-run').forEach((button) => button.remove());
  body.addEventListener(
    'click',
    async (event) => {
      if (!event.isTrusted) return;
      const action = codeBlockAction(event.target);
      if (!action) return;
      event.preventDefault();
      if (action.kind === 'run') {
        await performCodeBlockAction(action, async (shell, code) => {
          const result = await mount.api.ask({ method: 'run', shell, text: code });
          if (
            !result ||
            typeof result !== 'object' ||
            !('shell' in result) ||
            typeof result.shell !== 'string'
          ) {
            throw new Error('Could not open a console');
          }
          return result.shell;
        });
        return;
      }
      // The outer GPUI window owns the clipboard. An opaque sandbox has no
      // clipboard permission and must never request it from the browser.
      const button = action.button;
      if (button.disabled) return;
      button.disabled = true;
      try {
        await mount.api.ask({ method: 'copy', text: action.code });
        button.textContent = 'Copied';
        button.dataset.state = 'done';
      } catch {
        button.textContent = 'Not copied';
        button.dataset.state = 'failed';
      }
      setTimeout(
        () => {
          button.disabled = false;
          button.textContent = 'Copy';
          delete button.dataset.state;
        },
        button.dataset.state === 'done' ? 1500 : 2500,
      );
    },
    { signal: mount.signal },
  );
  body.querySelectorAll('a').forEach((anchor) => {
    const href = anchor.getAttribute('href');
    anchor.removeAttribute('href');
    if (!href || !/^https?:\/\//i.test(href)) return;
    anchor.setAttribute('role', 'link');
    anchor.tabIndex = 0;
    anchor.onclick = (event) => {
      event.preventDefault();
      void mount.api.ask({ method: 'open', url: href }).catch((error) => failure(mount, error));
    };
    anchor.onkeydown = (event) => {
      if (event.key === 'Enter') anchor.click();
    };
  });
  mount.stage.replaceChildren(body);
}

async function display(mount: Mount) {
  const kind = fileKind(mount.file);
  switch (kind) {
    case 'image':
      return picture(mount);
    case 'model':
      return model(mount);
    case 'document':
      return markdown(mount);
    case 'table':
      return table(mount);
    case 'video':
    case 'audio':
      return media(mount, kind);
    default:
      mount.stage.replaceChildren(element('div', 'notice', 'This file type cannot be opened.'));
  }
}

export function create(
  api: API,
  group: SentFiles,
  selected: number,
  sequence?: [number, number],
): FileBrowser {
  const { files } = group;
  const comparison = group.compare === true;
  const [offset, total] = sequence ?? [0, comparison ? 1 : files.length];
  const panes = new Map<string, SyncedPane>();
  const sync = new PaneSync(panes);
  const models = new Map<number, Model>();
  const visible = new Set<(show: boolean) => void>();
  const opened = new AbortController();
  let drawing = new AbortController();
  let active = true;
  let lighting: Lighting = 'studio';

  function move(by: number) {
    const index = selected + by;
    if (!active || index + offset < 0 || index + offset >= total) return;
    if (comparison || index < 0 || index >= files.length) {
      api.emit({ type: 'adjacent', forward: by > 0 });
      return;
    }
    selected = index;
    api.emit({ type: 'select', index });
    draw();
  }
  function draw() {
    drawing.abort();
    drawing = new AbortController();
    panes.clear();
    models.clear();
    visible.clear();
    const slots = comparison ? files.map((_, index) => index) : [selected];
    const file = files[selected];
    const root = element('main', comparison ? 'files comparison' : 'files');
    const top = element('header');
    const label = element('div', 'description');
    const title = element('strong', '', comparison ? comparisonName(files) : file.name);
    title.title = title.textContent || '';
    const detail = comparison
      ? comparisonDetail(files)
      : [
          file.width && file.height ? file.width + ' × ' + file.height : '',
          formatBytes(file.bytes),
        ]
          .filter(Boolean)
          .join(' · ');
    const position = total > 1 ? offset + selected + 1 + ' of ' + total : '';
    const line = element('div', 'file-line');
    line.append(title, element('span', 'detail', detail));
    if (position) line.append(element('span', 'position', position));
    label.setAttribute('aria-live','polite');
    label.append(line);
    if (group.caption) label.append(element('div', 'caption', group.caption));
    const close = () => api.emit({ type: 'close' });
    const exit = icon('close', 'Close', close);
    exit.classList.add('exit');
    top.append(label, exit);
    root.classList.toggle('stepping', total > 1);
    root.setAttribute('role','dialog');
    root.setAttribute('aria-label', title.textContent);
    root.tabIndex = -1;
    root.append(top);
    if (total > 1) {
      const back = icon('back', 'Previous file', () => move(-1));
      back.disabled = offset + selected === 0;
      back.classList.add('step','previous');
      const next = icon('next', 'Next file', () => move(1));
      next.disabled = offset + selected === total - 1;
      next.classList.add('step','next');
      root.append(back,next);
    }
    const singleImage = !comparison && fileKind(file) === 'image';
    root.classList.toggle('view-image', singleImage);
    const sizing = new ResizeObserver(() => {
      if (root.isConnected) root.style.setProperty('--heading', top.clientHeight+'px');
    });
    sizing.observe(top);
    drawing.signal.addEventListener('abort', () => sizing.disconnect(), { once:true });
    let pressed = false;
    root.addEventListener('pointerdown', e => {
      pressed = e.target === root && e.button === 0;
    });
    root.addEventListener('pointerup', e => {
      if (pressed && e.target === root) close();
      pressed = false;
    });
    root.addEventListener('pointercancel', () => { pressed = false; });
    const grid = element('div', 'panes');
    const shape = viewerColumns(slots.length);
    grid.style.setProperty('--wide', String(shape.wide));
    grid.style.setProperty('--tall', String(shape.tall));
    const controls = element('div', 'toolbar');
    const kinds = slots.map((slot) => fileKind(files[slot]));
    if (comparison && new Set(kinds).size < slots.length) {
      options(controls, 'Views', ['Free', 'Synced'], Number(sync.synced), (index) =>
        sync.setSynced(index === 1),
      );
    }
    const animated = () => [...models.values()].filter((state) => state.animated);
    const playing = () => animated().some((state) => state.playing);
    const play = icon('play', 'Play animations', () => {
      const next = !playing();
      for (const state of animated()) state.play(next);
    });
    play.hidden = true;
    if (kinds.includes('model')) {
      const modes: Lighting[] = ['studio', 'flat', 'realistic'];
      controls.append(play);
      options(
        controls,
        'Lighting',
        ['Studio', 'Flat', 'Realistic'],
        modes.indexOf(lighting),
        (index) => {
          lighting = modes[index];
          for (const state of models.values()) state.light(lighting);
        },
      );
    }
    const zoomable = kinds.some((kind) => kind === 'image' || kind === 'model');
    if (zoomable && !singleImage) {
      controls.append(
        element('div', 'spacer'),
        icon('plus', 'Zoom in', () => sync.zoom('expanded', 1.25)),
        icon('minus', 'Zoom out', () => sync.zoom('expanded', 0.8)),
        icon('reset', 'Reset views', () => sync.reset('expanded')),
      );
    }
    root.append(grid);
    if (zoomable) root.append(controls);
    const keepFocus = document.body.contains(document.activeElement) && document.activeElement !== document.body;
    document.body.replaceChildren(root);
    root.style.setProperty('--heading', top.clientHeight+'px');
    if (keepFocus) root.focus({preventScroll:true});
    for (const slot of slots) {
      const file = files[slot];
      const pane = element('section', 'pane');
      pane.setAttribute('aria-label', paneLabel(file));
      if (comparison) pane.append(element('div', 'pane-label', paneLabel(file)));
      const stage = element('div', 'stage');
      stage.append(element('div', 'notice', 'Loading…'));
      const tools = comparison ? element('div', 'pane-tools') : controls;
      pane.append(stage);
      if (comparison) pane.append(tools);
      grid.append(pane);
      const mount: Mount = {
        api,
        file,
        slot,
        stage,
        controls: tools,
        comparison,
        signal: drawing.signal,
        sync,
        select: move,
        retry: draw,
        register: (control) => panes.set(String(slot), control),
        visible: () => active,
        onVisibility(update) {
          visible.add(update);
          update(active);
        },
        lighting: () => lighting,
        modelState(state) {
          models.set(slot, state);
          play.hidden = !animated().length;
          labelIcon(
            play,
            playing() ? 'pause' : 'play',
            playing() ? 'Pause animations' : 'Play animations',
          );
        },
      };
      void display(mount).catch((cause) => failure(mount, cause));
    }
  }
  draw();
  addEventListener(
    'keydown',
    (event) => {
      if (
        event.defaultPrevented ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        (event.target instanceof Element && event.target.closest('[data-own-keys]'))
      )
        return;
      const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
      if (!step || total < 2) return;
      event.preventDefault();
      move(step);
    },
    { signal: opened.signal },
  );
  return {
    visible(show) {
      active = show;
      visible.forEach((update) => update(show));
    },
    destroy() {
      drawing.abort();
      opened.abort();
      panes.clear();
      models.clear();
      visible.clear();
    },
  };
}
