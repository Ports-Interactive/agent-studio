// The kit screens and visuals are made with (docs/decisions/one-kit-for-screens-and-visuals.md): the
// parts in kit/kit.css, the drawings of kit/kit.js as the global `kit`, and its icons, which a page
// that uses any of it starts with, in the reader's own look. Nothing of it reaches a page made
// without it, whose own names stay its own.
import { textSizes, type AppearanceSettings } from './appearance-settings';
import { fontStack } from './fonts';
import { rowTokens } from './row-ways';
import type { ThemeLook, ThemeMode } from './themes';

/** What a window of its own arrangement says of its look, where 1.x's settings have no word for it. */
export type OwnLook = {
  /** Values of the tokens the kit draws with, by their names in the window's own stylesheets. */
  values: Record<string, string>;
  /** Whether the window is drawn in pixels (kit/pixels.css). */
  pixels: boolean;
  /** How strong the lines around its parts are: `none`, `soft` or `strong`. */
  lines: string;
  /** Nothing in the window moves by itself. */
  still: boolean;
};
export type KitLook = { look: ThemeLook; settings: AppearanceSettings; own?: OwnLook };

/** Whether a page is made with the kit, by any of its names in it: it can come to them only so. */
export const usesKit = (source: string) => /\bkit\b|\bk-[a-z]/.test(source);

/** The tokens the kit's parts go by as theme.css has them, dark and light. */
export const kitTokens: Record<ThemeMode, Record<string, string>> = {
  dark: {
    '--bg': '#111113',
    '--surface-1': '#161618',
    '--surface-2': '#1c1c1f',
    '--surface-3': '#232327',
    '--surface-overlay': '#1a1a1d',
    '--hover': 'rgb(255 255 255 / 0.05)',
    '--active': 'rgb(255 255 255 / 0.08)',
    '--selected': 'rgb(255 255 255 / 0.075)',
    '--input-bg': 'rgb(255 255 255 / 0.03)',
    '--border': 'rgb(255 255 255 / 0.075)',
    '--border-strong': 'rgb(255 255 255 / 0.12)',
    '--border-hover': 'rgb(255 255 255 / 0.2)',
    '--text': '#ececee',
    '--text-secondary': '#b4b4bb',
    '--text-muted': '#8b8b94',
    '--text-faint': '#65656e',
    '--accent': '#c4e88c',
    '--accent-hover': '#d5f0aa',
    '--accent-fg': '#172107',
    '--accent-strong': '#c4e88c',
    '--accent-text': '#cbeb99',
    '--accent-soft': 'rgb(196 232 140 / 0.1)',
    '--accent-soft-hover': 'rgb(196 232 140 / 0.16)',
    '--accent-border': 'rgb(196 232 140 / 0.34)',
    '--focus-ring': 'rgb(196 232 140 / 0.7)',
    '--success': '#7ed6a2',
    '--warning': '#f2bd6b',
    '--danger': '#f4877d',
    '--info': '#8ebdf5',
    '--danger-solid': '#d44239',
    '--pace-good': '#9bdc86',
    '--pace-steady': '#8ec8fb',
    '--pace-watch': '#f5c877',
    '--pace-danger': '#f89f95',
    '--meter-track': 'rgb(255 255 255 / 0.08)',
    '--code-bg': '#0c0c0e',
    '--code-success': '#7ed6a2',
    '--code-danger': '#f4877d',
    '--scrollbar': 'rgb(255 255 255 / 0.1)',
    '--shadow-lg': '0 18px 48px rgb(0 0 0 / 0.46), 0 2px 8px rgb(0 0 0 / 0.26)',
  },
  light: {
    '--bg': '#ffffff',
    '--surface-1': '#ffffff',
    '--surface-2': '#f4f4f5',
    '--surface-3': '#eaeaec',
    '--surface-overlay': '#ffffff',
    '--hover': 'rgb(0 0 0 / 0.04)',
    '--active': 'rgb(0 0 0 / 0.07)',
    '--selected': 'rgb(0 0 0 / 0.06)',
    '--input-bg': '#ffffff',
    '--border': 'rgb(0 0 0 / 0.085)',
    '--border-strong': 'rgb(0 0 0 / 0.13)',
    '--border-hover': 'rgb(0 0 0 / 0.24)',
    '--text': '#18181b',
    '--text-secondary': '#3f3f46',
    '--text-muted': '#6b6b76',
    '--text-faint': '#9d9da7',
    '--accent': '#bde37c',
    '--accent-hover': '#acd862',
    '--accent-fg': '#1b2c06',
    '--accent-strong': '#6ba32a',
    '--accent-text': '#49770d',
    '--accent-soft': 'rgb(132 204 22 / 0.12)',
    '--accent-soft-hover': 'rgb(132 204 22 / 0.2)',
    '--accent-border': 'rgb(77 124 15 / 0.42)',
    '--focus-ring': 'rgb(77 124 15 / 0.7)',
    '--success': '#00783d',
    '--warning': '#a35200',
    '--danger': '#c22d27',
    '--info': '#2764c9',
    '--danger-solid': '#db3931',
    '--pace-good': '#007c3f',
    '--pace-steady': '#2764c9',
    '--pace-watch': '#a75600',
    '--pace-danger': '#c8332b',
    '--meter-track': 'rgb(0 0 0 / 0.08)',
    '--code-bg': '#f6f6f8',
    '--code-success': '#00783d',
    '--code-danger': '#c22d27',
    '--scrollbar': 'rgb(0 0 0 / 0.16)',
    '--shadow-lg': '0 16px 44px rgb(0 0 0 / 0.12), 0 2px 8px rgb(0 0 0 / 0.06)',
  },
};

/** The colors of a chart's series, in one order that holds for colorblind eyes on dark and on light. */
const series: Record<ThemeMode, string[]> = {
  dark: ['#338ced', '#e76624', '#00a888', '#d28e05', '#e24d8b'],
  light: ['#257de0', '#e8622a', '#009d80', '#c98500', '#d9558f'],
};
/** One pixel of the look drawn in pixels: two of the screen's at 150%. */
const CELL = 1.33333;

const pixels = (value: number) => `${Number(value.toFixed(3))}px`;

/**
 * The values the kit's parts are drawn with, as declarations: a theme's tokens as `--k-…`, with the
 * sizes, corners and letters of the reader's settings, or of the window that has its own arrangement.
 * Text is as large as the window's own whatever its frame's scale is.
 */
export function kitVariables({ look, settings, own }: KitLook, kind: 'visual' | 'screen'): string {
  const { base, tokens } = look;
  const { corners, fonts, ligatures, sizes } = settings;
  const role = kind === 'visual' ? 'chat' : 'interface';
  const scale = sizes[role] / textSizes[role].usual;
  const usual = kitTokens[base];
  // What runs and what is over, in the colors its reader has for them in the list of chats.
  const states = rowTokens(settings.rows, base, look.shown);
  const values: Record<string, string> = {
    ...usual,
    ...Object.fromEntries(Object.entries(tokens).filter(([name]) => name in usual)),
    '--c-work': states['--c-work'],
    '--c-done': states['--c-done'],
    '--fs': pixels(sizes.interface),
    '--fs-s': pixels(sizes.interface - 1),
    '--fs-xs': pixels(sizes.interface - 2),
    '--code-fs': pixels(sizes.code - 1.5),
    '--r1': pixels(5 * corners),
    '--r2': pixels(8 * corners),
    '--r3': pixels(12 * corners),
    '--r4': pixels(16 * corners),
    '--pill': corners === 0 ? '0px' : corners < 1 ? '4px' : '99px',
    '--dot': '99px',
    '--liga': ligatures ? 'normal' : 'none',
    ...own?.values,
  };
  if (own?.pixels) values['--p'] = pixels(CELL);
  for (const name of ['--fs', '--fs-s', '--fs-xs', '--code-fs', '--p'])
    if (values[name]) values[name] = pixels(Number.parseFloat(values[name]) / scale);
  const [line, light] = [values['--border'], base === 'light'];
  Object.assign(values, {
    // On a light ground, and where the lines are strong, a part's edge shows.
    '--edge': light || own?.lines === 'strong' ? line : 'transparent',
    '--edge-lit': light ? line : 'transparent',
    '--raised': values[light ? '--surface-1' : '--surface-2'],
    '--ui': fontStack(fonts.interface, 'interface'),
    '--mono': fontStack(fonts.code, 'code'),
    '--tracking': own?.pixels ? '0' : '-0.004em',
    '--breath': own?.still ? '0s' : '2.6s',
  });
  const written = Object.entries(values).map(
    ([name, value]) => `--k-${name.slice(2)}:${value.replace(/var\(--/g, 'var(--k-')}`,
  );
  // A family can have any name, and these stand in a style element.
  return [...written, ...series[base].map((color, i) => `--c${i + 1}:${color}`)]
    .join(';')
    .replace(/</g, '\\3c ');
}

/** The script as a page takes it: its functions its own, without the lines that explain them. */
const asWritten = (script: string) =>
  script
    .replace(/^export /gm, '')
    .replace(/^\s*\/\/.*$/gm, '')
    .replace(/^\s+/gm, '');
/** What a script element holds as data, whatever is in it. */
const literal = (value: unknown) => JSON.stringify(value).replace(/</g, '\\u003c');

/**
 * What a page made with the kit starts with: its parts, and `kit`, which draws. `inPixels` are the
 * icons of a window that may be drawn in pixels.
 */
export async function kitHead(source: string, inPixels: Record<string, string> = {}) {
  const [{ default: styles }, { default: script }, { default: icons }] = await Promise.all([
    import('./kit/kit.css?raw'),
    import('./kit/kit.js?raw'),
    import('./kit/icons.json'),
  ]);
  const all: Record<string, string> = icons;
  // A page without icons of its own has those a table's columns show.
  const named = /icon/i.test(source) ? Object.keys(all) : ['arrow-up', 'arrow-down'];
  const of = (list: Record<string, string>) =>
    literal(Object.fromEntries(named.flatMap((name) => (list[name] ? [[name, list[name]]] : []))));
  return `<style>${styles}</style><script>window.kit=(()=>{${asWritten(script)}
return studioKit(${of(all)},${of(inPixels)})})()</script>`;
}
