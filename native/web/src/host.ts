// The page every web view of the native window holds (native/src/web): it shows one piece of web
// content, as 1.x's window shows it and with the same modules, and tells the app what it needs to
// place it. A visual, an artifact or a screen runs in the same sandboxed frame as in 1.x, apart
// from this page and from the app.
import './older.js';
import theme from '../../../src/lib/theme.css?raw';
import './host.css';
import './own';
import { appearanceLook, readAppearance } from '$lib/appearance-settings';
import { teller, type FromApp, type Look, type Page, type Shown } from './app';
import { artifactFrame, screenFrame, visualFrame } from './frame';
import { mediaPage } from './media';
import { modelPage } from './model';
import { listen } from './system';
import { viewsPage } from './views';

// The app's tokens, without its fonts: this page writes no text of its own.
document.head.append(
  Object.assign(document.createElement('style'), {
    textContent: theme.replace(/@import[^;]*;/g, ''),
  }),
);

let page: Page | undefined;
let turn = 0;
let written: string[] = [];

/** The look on the root element, as src/lib/appearance.svelte.ts writes it. */
function shows({ appearance, mode, surface, own }: Look): Shown {
  const settings = readAppearance(appearance);
  const look = appearanceLook(settings, mode);
  const { dataset, style } = document.documentElement;
  dataset.theme = look.base;
  style.colorScheme = look.base;
  style.background = surface;
  for (const name of written) style.removeProperty(name);
  written = Object.keys(look.tokens);
  for (const [name, value] of Object.entries(look.tokens)) style.setProperty(name, value);
  return { look, settings, own };
}

function hear(message: FromApp) {
  if (message.type === 'show') {
    page?.close();
    const shown = shows(message.look);
    const content = message.page;
    turn = message.turn;
    const tell = teller(turn);
    switch (content.kind) {
      case 'visual':
        page = visualFrame(content, shown, tell);
        break;
      case 'artifact':
        page = artifactFrame(content, shown, tell);
        break;
      case 'screen':
        page = screenFrame(content, shown, tell);
        break;
      case 'model':
        page = modelPage(content, tell);
        break;
      case 'views':
        page = viewsPage(content, tell);
        break;
      default:
        page = mediaPage(content, tell);
    }
    document.body.replaceChildren(page.element);
  } else if (message.type === 'rest') {
    page?.close();
    page = undefined;
    document.body.replaceChildren();
  } else if (message.type === 'look') page?.restyle?.(shows(message.look));
  else page?.hear?.(message);
}

// The window closes what lies over it with Escape, whichever of the two has the keyboard.
window.addEventListener('keydown', ({ key, defaultPrevented }) => {
  // The full screen of a video goes with it.
  if (key !== 'Escape' || defaultPrevented || document.fullscreenElement) return;
  // A frame that was just pressed has the keyboard as far as this page knows, and gets it a moment later, since it is
  // another process: what is pressed until then comes here, and is for the page in the frame (inside.js).
  const has = document.activeElement;
  if (has instanceof HTMLIFrameElement)
    has.contentWindow?.postMessage({ type: 'studio-takes-escape' }, '*');
  else teller(turn)({ type: 'escape' });
});
listen(hear);
teller(0)({ type: 'ready' });
