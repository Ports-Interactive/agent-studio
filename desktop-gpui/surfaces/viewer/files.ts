import {
  chatColumns,
  paneAspect,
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
import { picker } from './picker';
import { picture } from './image';
import { participate } from './inline';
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
  inline = false,
  lighting: Lighting = 'studio',
): FileBrowser {
  const { files } = group;
  const comparison = group.compare === true;
  let [offset, total] = sequence ?? [0, comparison ? 1 : files.length];
  const panes = new Map<string, SyncedPane>();
  const sync = new PaneSync(panes);
  const models = new Map<number, Model>();
  const visible = new Set<(show: boolean) => void>();
  const opened = new AbortController();
  let drawing = new AbortController();
  let active = true;
  let arrange = () => {};
  const modes: Lighting[] = ['studio','flat','realistic'];
  let lights: ReturnType<typeof picker> | undefined;
  function setLighting(mode: Lighting) {
    if (mode===lighting) return;
    lighting=mode;
    lights?.choose(modes.indexOf(mode));
    for (const model of models.values()) model.light(mode);
  }

  function move(by: number) {
    const index = selected + by;
    if (inline || !active || index + offset < 0 || index + offset >= total) return;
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
    const line = element('div', 'file-line');
    const position = element('span','position');
    line.append(title, element('span', 'detail', detail), position);
    label.setAttribute('aria-live','polite');
    label.append(line);
    if (group.caption) label.append(element('div', 'caption', group.caption));
    const close = () => api.emit({ type: 'close' });
    const exit = icon('close', 'Close', close);
    exit.classList.add('exit');
    top.append(label, exit);
    root.setAttribute('aria-label', title.textContent);
    root.tabIndex = -1;
    const back = icon('back', 'Previous file', () => move(-1));
    const next = icon('next', 'Next file', () => move(1));
    back.classList.add('step','previous');
    next.classList.add('step','next');
    root.append(top, back, next);
    participate(root,api,()=>inline,drawing.signal);
    const singleImage = !comparison && fileKind(file) === 'image';
    root.classList.toggle('view-image', singleImage);
    let sentHeight = 0;
    let sizingFrame=0;
    // A placement can switch this same DOM from a clipped card to the whole
    // window. Applying a new heading inset while delivering a resize would
    // immediately resize its observed descendants again in WebKit.
    function measure() {
      sizingFrame=0;
      if (!root.isConnected) return;
      const inset=top.clientHeight+'px';
      if(root.style.getPropertyValue('--heading')!==inset) root.style.setProperty('--heading',inset);
      // Compute from width and natural tool heights only. A clipped frame keeps
      // its actual width even when only a strip of the card is being painted.
      const width = root.clientWidth;
      if (!inline || !width) return;
      const columns = width <= 520 ? card.narrow : card.wide;
      const rows = Math.ceil(slots.length / columns);
      const aspect = comparison ? paneAspect(files)
        : kinds[0] === 'video' ? file.width && file.height ? file.width / file.height : 16/9
        : 16/10;
      const extra = (selector: string) => Math.max(0,...Array.from(grid.querySelectorAll<HTMLElement>(selector),node=>node.offsetHeight));
      const stage = kinds[0] === 'audio' ? Math.max(extra('.audio-box'), 48)
        : (width-4*(columns-1))/columns/aspect;
      const body = kinds[0]==='model' && !comparison ? Math.max(stage,220) : stage;
      const height = Math.ceil((body+extra('.pane-caption')+(comparison?2:0))*rows+4*(rows-1)+controls.offsetHeight+(controls.offsetHeight?4:0));
      if (height > 0 && height !== sentHeight) {
        sentHeight = height;
        api.emit({type:'height', height});
      }
    }
    const sizing = new ResizeObserver(()=>{
      if (!sizingFrame) sizingFrame=requestAnimationFrame(measure);
    });
    sizing.observe(top);
    sizing.observe(root);
    drawing.signal.addEventListener('abort', () => {
      sizing.disconnect();
      cancelAnimationFrame(sizingFrame);
    }, {once:true});
    const scrim = (target: EventTarget | null) => target === root ||
      (target instanceof HTMLElement && target.hasAttribute('data-scrim'));
    let pressed = false;
    root.addEventListener('pointerdown', e => {
      pressed = !inline && scrim(e.target) && e.button === 0;
    });
    root.addEventListener('pointerup', e => {
      if (pressed && !inline && scrim(e.target)) close();
      pressed = false;
    });
    root.addEventListener('pointercancel', () => { pressed = false; });
    const grid = element('div', 'panes');
    const expand = icon('expand','Expand comparison', ()=>api.emit({type:'expand'}));
    expand.setAttribute('aria-haspopup','dialog');
    const full = viewerColumns(slots.length);
    const card = chatColumns(slots.length);
    arrange = () => {
      root.setAttribute('role', inline ? 'group' : 'dialog');
      root.classList.toggle('inline', inline);
      root.classList.toggle('stepping', !inline && total > 1);
      expand.hidden = !inline;
      top.hidden = inline;
      next.hidden = back.hidden = position.hidden = inline || total <= 1;
      back.disabled = offset + selected === 0;
      next.disabled = offset + selected === total - 1;
      position.textContent = offset + selected + 1 + ' of ' + total;
      grid.style.setProperty('--wide', String(inline ? card.wide : full.wide));
      grid.style.setProperty('--tall', String(inline ? card.narrow : full.tall));
      if (root.isConnected) root.style.setProperty('--heading', top.clientHeight + 'px');
    };
    arrange();
    const controls = element('div', 'toolbar');
    sizing.observe(controls);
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
    if(!singleImage) controls.append(element('div','spacer'));
    lights=undefined;
    if (kinds.includes('model')) {
      controls.append(play);
      lights=picker(
        controls,
        'Lighting',
        ['Studio', 'Flat', 'Realistic'],
        modes.indexOf(lighting),
        (index) => {
          const mode=modes[index];
          setLighting(mode);
          api.emit({type:'light',mode});
        },drawing.signal,
      );
    }
    const zoomable = kinds.some((kind) => kind === 'image' || kind === 'model');
    if (zoomable && !singleImage) {
      controls.append(
        icon('plus', 'Zoom in', () => sync.zoom('expanded', 1.25)),
        icon('minus', 'Zoom out', () => sync.zoom('expanded', 0.8)),
        icon('reset', 'Reset views', () => sync.reset('expanded')),
      );
    }
    if(comparison)controls.append(expand);
    const panel=element('div','file-panel');
    if(comparison||kinds[0]==='model')panel.classList.add('framed');
    if(kinds[0]==='audio')panel.classList.add('audio-view');
    panel.append(grid);
    if (zoomable) panel.append(controls);
    root.append(panel);
    const keepFocus = document.body.contains(document.activeElement) && document.activeElement !== document.body;
    document.body.replaceChildren(root);
    root.style.setProperty('--heading', top.clientHeight+'px');
    if (keepFocus) root.focus({preventScroll:true});
    for (const slot of slots) {
      const file = files[slot];
      const pane = element('section', 'pane');
      pane.setAttribute('aria-label', paneLabel(file));

      const stage = element('div', 'stage');
      stage.append(element('div', 'notice', 'Loading…'));
      const tools = comparison ? element('div', 'pane-tools') : controls;
      pane.append(stage);
      if (comparison) {
        const caption=element('div','pane-caption');
        const description=[file.width && file.height ? file.width+' × '+file.height : file.name.split('.').at(-1)?.toUpperCase(), formatBytes(file.bytes)].filter(Boolean).join(' · ');
        caption.title=file.name+' · '+description;
        caption.append(element('span','pane-label',paneLabel(file)),element('span','pane-detail',description),tools);
        pane.append(caption);
        sizing.observe(caption);
      }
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
        inline: () => inline,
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
    present(embedded, place) {
      inline = embedded;
      [offset, total] = place ?? [0, comparison ? 1 : files.length];
      arrange();
    },
    light: setLighting,
    pause() {
      document.querySelector('audio')?.pause();
    },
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
