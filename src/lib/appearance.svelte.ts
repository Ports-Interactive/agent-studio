// This device's appearance: Dark, Light or System, the theme each shows, fonts, sizes and layout,
// and whether the sidebar moves. theme.css holds a dark and a light look whole, by the root data-theme
// attribute; what another theme has of its own, and what the user changed, is written over it on the
// root element. See docs/standards/design-system.md.
import { tick } from 'svelte';
import {
  appearanceLook,
  appearanceText,
  defaultAppearance,
  mergedAppearance,
  newerText,
  openingLooks,
  readAppearance,
  rowsText,
  textSizes,
  zoomSteps,
  type AppearanceSettings,
} from './appearance-settings';
import { deviceStorage } from './device-storage';
import { rowTokens } from './row-ways';
import type { ThemeLook, ThemeMode } from './themes';
import { desktop, setWindowLook } from './transport';

export type ThemePreference = ThemeMode | 'system';

const modeKey = 'agent-studio.theme';
const settingsKey = 'agent-studio.appearance';
const rowsKey = 'agent-studio.rows';
const newerKey = 'agent-studio.appearance-newer';
/** What the script in app.html shows before the app has loaded. */
const openingKey = 'agent-studio.opening-looks';
/** How long changes made one after another, as a drag makes them, wait to be saved together. */
const saveAfter = 250;

class Appearance {
  preference = $state<ThemePreference>('dark');
  /** The appearance that shows: the preference, or the system's own under System. */
  mode = $state<ThemeMode>('dark');
  settings = $state.raw<AppearanceSettings>(defaultAppearance);
  /** What that appearance writes over theme.css, and the colors it shows. */
  look = $state.raw<ThemeLook>(appearanceLook(defaultAppearance, 'dark'));
  /** Whether what shows is dark or light, by its theme's background. */
  resolved = $derived(this.look.base);
  /** `--text-scale`, `--control-scale` and `--chat-scale`, for what is sized in code. */
  textScale = $derived(this.settings.sizes.interface / textSizes.interface.usual);
  controlScale = $derived(0.4 + 0.6 * this.textScale);
  chatScale = $derived(this.settings.sizes.chat / textSizes.chat.usual);
}
export const appearance = new Appearance();

/** The system's, or on the desktop what its window was told (`tellWindow`), which System takes back. */
let systemLight: MediaQueryList | undefined;

function shown(): { mode: ThemeMode; look: ThemeLook } {
  const { preference, settings } = appearance;
  const mode = preference === 'system' ? (systemLight?.matches ? 'light' : 'dark') : preference;
  return { mode, look: appearanceLook(settings, mode) };
}

/** What is written on the root element now. */
let written: Record<string, string> = {};
function apply({ mode, look } = shown()) {
  appearance.mode = mode;
  appearance.look = look;
  const { classList, dataset, style } = document.documentElement;
  dataset.theme = look.base;
  // What moves in the sidebar moves only under it (sidebarMoves in sidebar-motion.ts).
  classList.toggle('sidebar-motion', appearance.settings.sidebarMotion);
  // The ways the sidebar's rows look while their chats work, once they ended and after that, which
  // their styles ask for, with the colors of each state (row-ways.ts).
  const { rows } = appearance.settings;
  dataset.rowWork = rows.work.join(' ');
  dataset.rowMark = rows.mark.join(' ');
  dataset.rowRead = rows.read.join(' ');
  dataset.rowLight = rows.light.join(' ');
  const tokens = { ...look.tokens, ...rowTokens(rows, look.base, look.shown) };
  for (const name of Object.keys(written)) if (!(name in tokens)) style.removeProperty(name);
  for (const [name, value] of Object.entries(tokens))
    if (written[name] !== value) style.setProperty(name, value);
  written = tokens;
  document
    .querySelector('meta[name="theme-color"]')
    ?.setAttribute('content', look.shown.background);
}

// Another theme, or the system's changing under System, crosses over from the old colours instead
// of flashing (styles.css times it). It applies at once when the colours stay, in a hidden window,
// under reduced motion and in engines without view transitions.
function crossOver() {
  const next = shown();
  if (
    (next.look.base === appearance.look.base &&
      JSON.stringify(next.look.tokens) === JSON.stringify(appearance.look.tokens)) ||
    typeof document.startViewTransition !== 'function' ||
    document.visibilityState !== 'visible' ||
    matchMedia('(prefers-reduced-motion: reduce)').matches
  )
    return apply(next);
  document
    .startViewTransition(() => {
      // Read again: another change may have come before the old colours were captured.
      apply();
      // Components reading the theme update before the new colours are captured.
      return tick();
    })
    .ready.catch(() => {
      // A transition the browser skips still applies the theme.
    });
}

/** What the device keeps, as this page saw it last. */
const kept: { preference: ThemePreference; settings: AppearanceSettings } = {
  preference: 'dark',
  settings: defaultAppearance,
};
/** Takes in what the device keeps by now, beside what was changed here and has yet to be saved. */
function take(storage = deviceStorage()) {
  const saved = storage?.getItem(modeKey);
  const preference = saved === 'light' || saved === 'system' ? saved : 'dark';
  if (appearance.preference === kept.preference) appearance.preference = preference;
  const [text, rows, newer] = [settingsKey, rowsKey, newerKey].map(
    (key) => storage?.getItem(key) ?? null,
  );
  const settings = readAppearance(text, rows, newer);
  appearance.settings = mergedAppearance(kept.settings, appearance.settings, settings);
  Object.assign(kept, { preference, settings });
}
function read() {
  try {
    take();
  } catch {
    // Storage can be unavailable in private windows; the app's own look still applies.
  }
}

let saving: ReturnType<typeof setTimeout> | undefined;
function save() {
  clearTimeout(saving);
  saving = undefined;
  try {
    const storage = deviceStorage();
    // Another tab may have saved something else since, which this one has yet to hear of.
    take(storage);
    const { preference, settings } = appearance;
    storage?.setItem(modeKey, preference);
    for (const [key, text] of [
      [settingsKey, appearanceText(settings)],
      [rowsKey, rowsText(settings)],
      [newerKey, newerText(settings)],
    ] as const)
      if (text) storage?.setItem(key, text);
      else storage?.removeItem(key);
    storage?.setItem(openingKey, openingLooks(settings));
    Object.assign(kept, { preference, settings });
  } catch {
    // The choices still apply for this session.
  }
  tellWindow();
}
/**
 * The desktop window keeps its background, its zoom and whether it is dark or light, to open that
 * way next time. They are those chosen, which the page may still be crossing over to.
 */
function tellWindow() {
  if (!desktop()) return;
  const { look } = shown();
  void setWindowLook({
    background: look.shown.background,
    zoom: appearance.settings.zoom,
    theme: appearance.preference === 'system' ? null : look.base,
  }).catch(() => {
    // The page shows its own colors either way.
  });
}

/**
 * The window opens in the background it kept and shows through its page until it hears from it
 * (src-tauri/src/appearance.rs), which is once the browser reports the page's first frame.
 */
function tellWindowOnceDrawn() {
  if (!desktop()) return;
  if (!PerformanceObserver.supportedEntryTypes.includes('paint')) return tellWindow();
  new PerformanceObserver((_, observer) => {
    observer.disconnect();
    tellWindow();
  }).observe({ type: 'paint', buffered: true });
}

export function initAppearance() {
  if (typeof window === 'undefined') return;
  if (!systemLight) {
    systemLight = window.matchMedia('(prefers-color-scheme: light)');
    systemLight.addEventListener('change', () => {
      if (appearance.preference !== 'system') return;
      crossOver();
      tellWindow();
    });
    // Another tab of the Viewer changed it.
    window.addEventListener('storage', (event) => {
      if (event.key !== null && ![modeKey, settingsKey, rowsKey, newerKey].includes(event.key))
        return;
      read();
      crossOver();
    });
    window.addEventListener('pagehide', () => saving && save());
    if (desktop()) window.addEventListener('keydown', zoomKeys);
  }
  read();
  // What the script in app.html showed until now.
  const { style } = document.documentElement;
  style.removeProperty('background-color');
  if (!written['--bg']) style.removeProperty('--bg');
  apply();
  tellWindowOnceDrawn();
}

export function setThemePreference(preference: ThemePreference) {
  appearance.preference = preference;
  crossOver();
  save();
}

/** Changes what Settings → Appearance keeps; `fade` crosses over to another theme's colors. */
export function changeAppearance(
  change: (settings: AppearanceSettings) => AppearanceSettings,
  { fade = false } = {},
) {
  appearance.settings = change(appearance.settings);
  if (fade) crossOver();
  else apply();
  saving ??= setTimeout(save, saveAfter);
}

/** Shows everything larger or smaller by one step, or at its usual size (0). */
export function stepZoom(direction: 1 | -1 | 0) {
  const { zoom } = appearance.settings;
  const next =
    direction > 0
      ? zoomSteps.find((step) => step > zoom + 0.001)
      : direction < 0
        ? zoomSteps.findLast((step) => step < zoom - 0.001)
        : 1;
  if (next === undefined || next === zoom) return;
  appearance.settings = { ...appearance.settings, zoom: next };
  // At once, rather than with the changes of a drag.
  save();
}
/** Ctrl (Cmd on a Mac) with +, - and 0, as in a browser. */
function zoomKeys(event: KeyboardEvent) {
  if (event.defaultPrevented || event.altKey || !(event.ctrlKey || event.metaKey)) return;
  const direction =
    event.key === '+' || event.key === '='
      ? 1
      : event.key === '-' || event.key === '_'
        ? -1
        : event.key === '0'
          ? 0
          : undefined;
  if (direction === undefined) return;
  event.preventDefault();
  stepZoom(direction);
}
