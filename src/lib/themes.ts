// Themes: the colours a theme names and the design tokens (theme.css) they become. theme.css holds
// the two built-in looks whole, and every other theme writes over one of them only the tokens its
// colours decide, so a token added there later shows in every theme. See
// docs/standards/design-system.md.
import { z } from 'zod';
import {
  black,
  contrast,
  difference,
  fromOklch,
  inkOn,
  isDark,
  luminance,
  mix,
  parseColor,
  readable,
  toHex,
  toOklch,
  white,
  withAlpha,
  type Rgb,
} from './colors';

export type ThemeMode = 'dark' | 'light';

/** The colours every theme names. */
export const mainColors = ['accent', 'background', 'text'] as const;
/** The colours a theme may name, which otherwise follow the main ones. */
export const otherColors = [
  'sidebar',
  'surface',
  'border',
  'bubble',
  'secondary',
  'muted',
  'success',
  'warning',
  'danger',
  'info',
  'code',
  'keyword',
  'string',
  'number',
  'title',
  'type',
  'comment',
  'model',
  'commands',
] as const;
export type MainColor = (typeof mainColors)[number];
export type OtherColor = (typeof otherColors)[number];
export type ColorKey = MainColor | OtherColor;
export type ThemeColors = Record<MainColor, string> & Partial<Record<OtherColor, string>>;

export type Theme = {
  id: string;
  name: string;
  /** Whether it is chosen for the dark or the light appearance. */
  mode: ThemeMode;
  colors: ThemeColors;
  /** How far text, lines and surfaces stand apart, from -1 to 1, with 0 as theme.css has them. */
  contrast?: number;
  /** The built-in theme one of the user's own began as. */
  from?: string;
};

const colorSchema = z.string().transform((value, context) => {
  const color = parseColor(value);
  if (color) return toHex(color);
  context.addIssue({ code: 'custom', message: 'Not a color' });
  return z.NEVER;
});
/** The theme's colours with only the ones it names. */
const named = (colors: ThemeColors) =>
  Object.fromEntries(
    [...mainColors, ...otherColors].flatMap((key) => (colors[key] ? [[key, colors[key]]] : [])),
  ) as ThemeColors;
// A colour this release cannot read follows the main ones instead of refusing the theme.
const otherSchema = colorSchema.optional().catch(undefined);
const colorsSchema = z
  .object({
    accent: colorSchema,
    background: colorSchema,
    text: colorSchema,
    ...(Object.fromEntries(otherColors.map((key) => [key, otherSchema])) as Record<
      OtherColor,
      typeof otherSchema
    >),
  })
  .transform((colors) => named(colors as ThemeColors));
const nameSchema = z
  .string()
  .transform((name) => name.replace(/[\u0000-\u001f\u007f-\u009f]+/g, ' ').trim())
  .refine((name) => !!name);
const contrastSchema = z.number().min(-1).max(1);
/** One of the user's own themes, as this device keeps it. */
export const ownThemeSchema = z.object({
  id: z.string().min(1),
  name: nameSchema,
  mode: z.enum(['dark', 'light']),
  colors: colorsSchema,
  contrast: contrastSchema.optional().catch(undefined),
  from: z.string().optional().catch(undefined),
});

/** A theme as text to paste on another device. */
export function themeText(theme: Theme) {
  return JSON.stringify(
    {
      name: theme.name,
      mode: theme.mode,
      colors: named(theme.colors),
      ...(theme.contrast ? { contrast: theme.contrast } : {}),
    },
    null,
    2,
  );
}

/** The theme a pasted text holds, or nothing when it holds none. */
export function readThemeText(text: string): Omit<Theme, 'id'> | undefined {
  // A theme copied from a chat may come in its code fence.
  const body = text.trim().replace(/^```[^\n]*\n([\s\S]*?)\n?```$/, '$1');
  let value: unknown;
  try {
    value = JSON.parse(body);
  } catch {
    return;
  }
  const theme = z
    .object({
      name: nameSchema.catch('Imported theme'),
      mode: z.enum(['dark', 'light']).optional().catch(undefined),
      colors: colorsSchema,
      contrast: contrastSchema.optional().catch(undefined),
    })
    .safeParse(value);
  if (!theme.success) return;
  const { name, mode, colors, contrast } = theme.data;
  return {
    name,
    mode: mode ?? (isDark(rgb(colors.background)) ? 'dark' : 'light'),
    colors,
    ...(contrast ? { contrast } : {}),
  };
}

/** What the app begins with. */
export const defaultTheme: Record<ThemeMode, string> = { dark: 'leaf-dark', light: 'leaf-light' };
/** The looks theme.css holds whole, which write nothing over it. Releases before 2.0.6 began with them. */
export const sheetTheme: Record<ThemeMode, string> = { dark: 'graphite', light: 'paper' };

const preset = (
  id: string,
  name: string,
  mode: ThemeMode,
  [background, text, accent]: [string, string, string],
  others: Partial<Record<OtherColor, string>> = {},
): Theme => ({ id, name, mode, colors: { accent, background, text, ...others } });

/** The built-in themes: Agent Studio's own, then well-known editor palettes by their authors. */
export const presets: Theme[] = [
  // The ground of Graphite under a clear green, with a blue and that green for what a reply's time went to.
  preset('leaf-dark', 'Leaf Dark', 'dark', ['#111113', '#ececee', '#7cdd93'], {
    sidebar: '#0c0c0e',
    model: '#5296ee',
    commands: '#7cdd93',
  }),
  preset('graphite', 'Graphite', 'dark', ['#111113', '#ececee', '#c4e88c'], {
    sidebar: '#0c0c0e',
  }),
  preset('black', 'Black', 'dark', ['#000000', '#ededf0', '#c4e88c'], {
    sidebar: '#000000',
    surface: '#0b0b0d',
    code: '#08080a',
  }),
  preset('midnight', 'Midnight', 'dark', ['#0e1320', '#e3e9f5', '#7cc4ff'], {
    sidebar: '#0a0e18',
  }),
  preset('github-dark', 'GitHub Dark', 'dark', ['#0d1117', '#e6edf3', '#58a6ff'], {
    sidebar: '#010409',
    surface: '#151b23',
    success: '#3fb950',
    warning: '#d29922',
    danger: '#f85149',
    info: '#58a6ff',
    keyword: '#ff7b72',
    string: '#a5d6ff',
    number: '#79c0ff',
    title: '#d2a8ff',
    type: '#ffa657',
    comment: '#8b949e',
  }),
  preset('one-dark', 'One Dark', 'dark', ['#282c34', '#c5cad3', '#61afef'], {
    sidebar: '#21252b',
    code: '#21252b',
    success: '#98c379',
    warning: '#e5c07b',
    danger: '#e06c75',
    info: '#61afef',
    keyword: '#c678dd',
    string: '#98c379',
    number: '#d19a66',
    title: '#61afef',
    type: '#e5c07b',
    comment: '#7f848e',
  }),
  preset('tokyo-night', 'Tokyo Night', 'dark', ['#1a1b26', '#c0caf5', '#7aa2f7'], {
    sidebar: '#16161e',
    code: '#16161e',
    success: '#9ece6a',
    warning: '#e0af68',
    danger: '#f7768e',
    info: '#7dcfff',
    keyword: '#bb9af7',
    string: '#9ece6a',
    number: '#ff9e64',
    title: '#7aa2f7',
    type: '#2ac3de',
    comment: '#6b75a3',
  }),
  preset('catppuccin-mocha', 'Catppuccin Mocha', 'dark', ['#1e1e2e', '#cdd6f4', '#cba6f7'], {
    sidebar: '#181825',
    code: '#181825',
    success: '#a6e3a1',
    warning: '#f9e2af',
    danger: '#f38ba8',
    info: '#89b4fa',
    keyword: '#cba6f7',
    string: '#a6e3a1',
    number: '#fab387',
    title: '#89b4fa',
    type: '#f9e2af',
    comment: '#9399b2',
  }),
  preset('dracula', 'Dracula', 'dark', ['#282a36', '#f8f8f2', '#bd93f9'], {
    sidebar: '#21222c',
    code: '#21222c',
    success: '#50fa7b',
    warning: '#ffb86c',
    danger: '#ff6e6e',
    info: '#8be9fd',
    keyword: '#ff79c6',
    string: '#f1fa8c',
    number: '#bd93f9',
    title: '#50fa7b',
    type: '#8be9fd',
    comment: '#7c8bbd',
  }),
  preset('nord', 'Nord', 'dark', ['#2e3440', '#eceff4', '#88c0d0'], {
    sidebar: '#292e39',
    code: '#292e39',
    success: '#a3be8c',
    warning: '#ebcb8b',
    danger: '#e08d95',
    info: '#81a1c1',
    keyword: '#81a1c1',
    string: '#a3be8c',
    number: '#c8a3c1',
    title: '#88c0d0',
    type: '#8fbcbb',
    comment: '#8490a8',
  }),
  preset('rose-pine', 'Rosé Pine', 'dark', ['#191724', '#e0def4', '#c4a7e7'], {
    sidebar: '#16141f',
    surface: '#1f1d2e',
    code: '#16141f',
    success: '#9ccfd8',
    warning: '#f6c177',
    danger: '#eb6f92',
    info: '#c4a7e7',
    keyword: '#5fa8c4',
    string: '#f6c177',
    number: '#ebbcba',
    title: '#ebbcba',
    type: '#9ccfd8',
    comment: '#908caa',
  }),
  preset('gruvbox-dark', 'Gruvbox Dark', 'dark', ['#282828', '#ebdbb2', '#fabd2f'], {
    sidebar: '#1d2021',
    code: '#1d2021',
    success: '#b8bb26',
    warning: '#fabd2f',
    danger: '#fb6a57',
    info: '#83a598',
    keyword: '#fb6a57',
    string: '#b8bb26',
    number: '#d3869b',
    title: '#8ec07c',
    type: '#fabd2f',
    comment: '#a39485',
  }),
  preset('everforest-dark', 'Everforest Dark', 'dark', ['#2d353b', '#d3c6aa', '#a7c080'], {
    sidebar: '#232a2e',
    code: '#232a2e',
    success: '#a7c080',
    warning: '#dbbc7f',
    danger: '#e67e80',
    info: '#7fbbb3',
    keyword: '#e67e80',
    string: '#a7c080',
    number: '#d699b6',
    title: '#83c092',
    type: '#dbbc7f',
    comment: '#96a39b',
  }),
  preset('solarized-dark', 'Solarized Dark', 'dark', ['#002b36', '#a9b7b7', '#2aa198'], {
    sidebar: '#00212b',
    code: '#00212b',
    success: '#95a810',
    warning: '#c99a0b',
    danger: '#f0655f',
    info: '#3d9fe4',
    keyword: '#95a810',
    string: '#2fb5ab',
    number: '#e368a5',
    title: '#3d9fe4',
    type: '#c99a0b',
    comment: '#728c95',
  }),
  preset('leaf-light', 'Leaf Light', 'light', ['#ffffff', '#18181b', '#1d8749'], {
    sidebar: '#f6f6f7',
    model: '#2a75d8',
    commands: '#1f8a4b',
  }),
  preset('paper', 'Paper', 'light', ['#ffffff', '#18181b', '#bde37c'], { sidebar: '#f6f6f7' }),
  preset('sepia', 'Sepia', 'light', ['#f8f1e3', '#3b2f22', '#a85f2a'], {
    sidebar: '#efe6d3',
    code: '#f1e8d6',
  }),
  preset('github-light', 'GitHub Light', 'light', ['#ffffff', '#1f2328', '#0969da'], {
    sidebar: '#f6f8fa',
    code: '#f6f8fa',
    success: '#1a7f37',
    warning: '#9a6700',
    danger: '#cf222e',
    info: '#0969da',
    keyword: '#cf222e',
    string: '#0a3069',
    number: '#0550ae',
    title: '#6639ba',
    type: '#953800',
    comment: '#6e7781',
  }),
  preset('one-light', 'One Light', 'light', ['#fafafa', '#383a42', '#3568d8'], {
    sidebar: '#f0f0f1',
    code: '#f0f0f1',
    success: '#357f34',
    warning: '#956600',
    danger: '#d2402f',
    info: '#3568d8',
    keyword: '#a626a4',
    string: '#357f34',
    number: '#986801',
    title: '#3568d8',
    type: '#956600',
    comment: '#83858c',
  }),
  preset('catppuccin-latte', 'Catppuccin Latte', 'light', ['#eff1f5', '#4c4f69', '#8839ef'], {
    sidebar: '#e6e9ef',
    code: '#e6e9ef',
    success: '#2f7f1e',
    warning: '#a35f00',
    danger: '#d20f39',
    info: '#1e66f5',
    keyword: '#8839ef',
    string: '#2f7f1e',
    number: '#c04a00',
    title: '#1e66f5',
    type: '#a35f00',
    comment: '#7c7f93',
  }),
  preset('rose-pine-dawn', 'Rosé Pine Dawn', 'light', ['#faf4ed', '#464261', '#286983'], {
    sidebar: '#f2e9e1',
    code: '#f4ece4',
    success: '#2f7482',
    warning: '#a3650d',
    danger: '#a8526a',
    info: '#7b6297',
    keyword: '#286983',
    string: '#a3650d',
    number: '#b25a55',
    title: '#b25a55',
    type: '#2f7482',
    comment: '#797593',
  }),
  preset('gruvbox-light', 'Gruvbox Light', 'light', ['#fbf1c7', '#3c3836', '#af3a03'], {
    sidebar: '#f2e5bc',
    code: '#f2e5bc',
    success: '#6d690c',
    warning: '#95600c',
    danger: '#9d0006',
    info: '#076678',
    keyword: '#9d0006',
    string: '#6d690c',
    number: '#8f3f71',
    title: '#38694a',
    type: '#95600c',
    comment: '#7c6f64',
  }),
  preset('everforest-light', 'Everforest Light', 'light', ['#fdf6e3', '#4f5b62', '#627b00'], {
    sidebar: '#f4f0d9',
    code: '#f4f0d9',
    success: '#627b00',
    warning: '#a06800',
    danger: '#d03a38',
    info: '#2577a8',
    keyword: '#d03a38',
    string: '#627b00',
    number: '#b34b93',
    title: '#24825a',
    type: '#a06800',
    comment: '#7b8876',
  }),
  preset('solarized-light', 'Solarized Light', 'light', ['#fdf6e3', '#4b6068', '#1c74b3'], {
    sidebar: '#eee8d5',
    code: '#f4edda',
    success: '#637200',
    warning: '#8d6a00',
    danger: '#cb2a27',
    info: '#1c74b3',
    keyword: '#637200',
    string: '#1b7a73',
    number: '#c42c78',
    title: '#1c74b3',
    type: '#8d6a00',
    comment: '#748488',
  }),
];
const presetsById = new Map(presets.map((theme) => [theme.id, theme]));
export const presetTheme = (id?: string) => (id ? presetsById.get(id) : undefined);

/** Accents to start from, the app's own first, as bright or as deep as each look carries them. */
export const accents: Record<ThemeMode, { name: string; color: string }[]> = {
  dark: [
    { name: 'Lime', color: '#c4e88c' },
    { name: 'Green', color: '#7cdd93' },
    { name: 'Teal', color: '#5fd3cf' },
    { name: 'Blue', color: '#71b2fb' },
    { name: 'Violet', color: '#aa94fd' },
    { name: 'Pink', color: '#f79cd0' },
    { name: 'Red', color: '#fb8276' },
    { name: 'Orange', color: '#fca864' },
    { name: 'Yellow', color: '#eed469' },
    { name: 'Silver', color: '#ced2db' },
  ],
  light: [
    { name: 'Lime', color: '#bde37c' },
    { name: 'Green', color: '#1b9247' },
    { name: 'Teal', color: '#048c89' },
    { name: 'Blue', color: '#0075d2' },
    { name: 'Violet', color: '#7850da' },
    { name: 'Pink', color: '#cd3f9b' },
    { name: 'Red', color: '#d73431' },
    { name: 'Orange', color: '#ce7005' },
    { name: 'Yellow', color: '#f2c94c' },
    { name: 'Ink', color: '#33363d' },
  ],
};

// How much of the text colour each neutral holds over the background, and how opaque the text
// colour is in lines and washes, as theme.css draws the two built-in looks.
const neutrals = {
  dark: {
    surface: 0.023,
    raised: 0.05,
    high: 0.085,
    overlay: 0.041,
    inverse: 1,
    prose: 0.92,
    secondary: 0.748,
    muted: 0.565,
    faint: 0.392,
    comment: 0.5,
    codeText: 0.93,
    paceMuted: 0.645,
    overhead: 0.495,
    unknown: 0.265,
    rest: 0.32,
    even: 0.195,
    hover: 0.05,
    active: 0.08,
    selected: 0.075,
    border: 0.08,
    strong: 0.128,
    borderHover: 0.21,
    input: 0.03,
    inlineCode: 0.07,
    track: 0.08,
    unmeasured: 0.1,
    scrollbar: 0.1,
    scrollbarHover: 0.2,
  },
  light: {
    surface: 0,
    raised: 0.048,
    high: 0.091,
    overlay: 0,
    inverse: 1,
    prose: 0.935,
    secondary: 0.831,
    muted: 0.641,
    faint: 0.424,
    comment: 0.506,
    codeText: 0.935,
    paceMuted: 0.494,
    overhead: 0.494,
    unknown: 0.234,
    rest: 0.27,
    even: 0.163,
    hover: 0.044,
    active: 0.077,
    selected: 0.066,
    border: 0.093,
    strong: 0.143,
    borderHover: 0.264,
    input: 0,
    inlineCode: 0.055,
    track: 0.088,
    unmeasured: 0.132,
    scrollbar: 0.176,
    scrollbarHover: 0.33,
  },
};

/**
 * theme.css's own status, syntax, time and series colours, which a theme keeps until it names its own.
 * themes.test.ts holds them equal to that file.
 */
export const baseColors = {
  dark: {
    '--success': '#7ed6a2',
    '--warning': '#f2bd6b',
    '--danger': '#f4877d',
    '--info': '#8ebdf5',
    '--pace-good': '#9bdc86',
    '--pace-steady': '#8ec8fb',
    '--pace-watch': '#f5c877',
    '--pace-danger': '#f89f95',
    '--syntax-keyword': '#d0a8f0',
    '--syntax-string': '#b9df86',
    '--syntax-number': '#f0b77e',
    '--syntax-title': '#8fc0f6',
    '--syntax-type': '#7fd3c3',
    '--time-model': '#3987e5',
    '--time-work': '#199e70',
    '--viz-1': '#c4e88c',
    '--viz-2': '#85cfc4',
    '--viz-3': '#ebb57c',
    '--viz-4': '#b9a6e6',
    '--viz-5': '#e5a1b1',
    '--viz-6': '#8fbdf0',
  },
  light: {
    '--success': '#00783d',
    '--warning': '#a35200',
    '--danger': '#c22d27',
    '--info': '#2764c9',
    '--pace-good': '#007c3f',
    '--pace-steady': '#2764c9',
    '--pace-watch': '#a75600',
    '--pace-danger': '#c8332b',
    '--syntax-keyword': '#8a3fd1',
    '--syntax-string': '#377610',
    '--syntax-number': '#a84e00',
    '--syntax-title': '#1965ca',
    '--syntax-type': '#007470',
    '--time-model': '#2a78d6',
    '--time-work': '#1baf7a',
    '--viz-1': '#5f9a1f',
    '--viz-2': '#178f82',
    '--viz-3': '#d27a22',
    '--viz-4': '#7657c4',
    '--viz-5': '#cc4a6e',
    '--viz-6': '#3478d0',
  },
} satisfies Record<ThemeMode, Record<string, string>>;

const rgb = (color: string) => parseColor(color)!;

export type ThemeLook = {
  /** Which of theme.css's two looks the theme writes over. */
  base: ThemeMode;
  /** The tokens it writes, by name; none for the two built-in looks. */
  tokens: Record<string, string>;
  /** The colours it shows, the ones it leaves to the main ones worked out. */
  shown: Record<ColorKey, string>;
};

/**
 * The tokens a theme's colours become. The main colours decide the neutrals, in the proportions
 * theme.css draws them, and everything tinted by the accent; a colour the theme names wins over
 * the one worked out for it. Text stays readable whatever was picked (4.5:1, and 3:1 for a colour
 * named for one kind of text), so no choice can hide the controls that change it back.
 */
export function themeLook(theme: Pick<Theme, 'colors' | 'contrast'>): ThemeLook {
  const { colors } = theme;
  const background = rgb(colors.background);
  const dark = isDark(background);
  const base: ThemeMode = dark ? 'dark' : 'light';
  const text = readable(rgb(colors.text), [background], 4.5);
  const step = neutrals[base];
  const k = theme.contrast ?? 0;
  // Text levels move towards the text colour, surfaces and lines apart from the background.
  const level = (share: number) => (k >= 0 ? share + (1 - share) * k * 0.6 : share * (1 + k * 0.3));
  const layer = (share: number) => share * (k >= 0 ? 1 + k : 1 + k * 0.7);
  const line = (alpha: number) => alpha * (k >= 0 ? 1 + k * 1.6 : 1 + k * 0.6);
  const over = (share: number) => mix(background, text, share);
  const wash = (alpha: number) => withAlpha(text, line(alpha));
  /** A colour the theme names, kept readable where it is drawn. */
  const own = (key: OtherColor, grounds: Rgb[] = [background]) =>
    colors[key] ? readable(rgb(colors[key]), grounds, 3) : undefined;

  // Below the background: darker, or lighter where nothing is darker than black.
  const below = (share: number) =>
    dark
      ? luminance(background) < 0.002
        ? over(share * 0.13)
        : mix(background, black, share)
      : over(share * 0.135);
  // The sidebar holds the same text as the rest, so it stays light or dark enough for it.
  let sidebar = colors.sidebar ? rgb(colors.sidebar) : below(0.28);
  for (let left = 12; left > 0 && contrast(text, sidebar) < 4.5; left--)
    sidebar = mix(sidebar, background, 0.25);
  const surface = colors.surface ? rgb(colors.surface) : over(layer(step.surface));
  // Cards a theme colours itself carry the layers above them.
  const above = (share: number) =>
    colors.surface ? mix(surface, text, layer(share) * 0.75) : over(layer(share));
  const raised = above(step.raised);
  const high = above(step.high);
  const overlay = colors.surface ? surface : over(layer(step.overlay));
  const code = colors.code ? rgb(colors.code) : below(0.28);
  const grounds = [background, sidebar, surface, raised];

  const secondary = own('secondary') ?? readable(over(level(step.secondary)), grounds, 4.5);
  const muted = own('muted', [background, sidebar]) ?? readable(over(level(step.muted)), grounds, 4.5);
  const faint = readable(over(level(step.faint)), [background], 2.6);
  // The greyest that still reads on the sidebar, and never brighter than the muted text.
  const quiet = readable(
    mix(muted, faint, 0.47),
    [sidebar],
    Math.min(4.5, contrast(muted, sidebar)),
  );
  const border = colors.border ? rgb(colors.border) : undefined;

  const accent = rgb(colors.accent);
  const { l, c, h } = toOklch(accent);
  // A pale accent darkened for a light ground gains the chroma a deeper colour can carry.
  const deeper = (onto: Rgb[], ratio: number) => {
    const color = readable(accent, onto, ratio);
    if (dark || toHex(color) === toHex(accent)) return color;
    const tone = toOklch(color);
    const gain = 1 + Math.min(0.3, Math.max(0, l - tone.l) * 1.5);
    return readable(fromOklch({ ...tone, c: c * gain, h }), onto, ratio);
  };
  const strong = deeper([background], 3);
  /** `onto`, and each of them under a wash of `color`, as what is chosen or tells of a status lies on. */
  const washed = (onto: Rgb[], color: Rgb, alpha: number) => [
    ...onto,
    ...onto.map((ground) => mix(ground, color, alpha)),
  ];
  const chosenOn = washed(grounds, strong, dark ? 0.1 : 0.12);
  const accentText = dark
    ? readable(mix(accent, white, 0.12), chosenOn, 4.5)
    : deeper(chosenOn, 4.6);
  // The same as it is pointed at, on the stronger wash that has then.
  const pointedOn = washed([background, sidebar, surface], strong, dark ? 0.16 : 0.2);
  const pointedText = readable(mix(accentText, text, 0.3), pointedOn, 4.5);
  // What tints behind and around text: on a light ground, the darker accent keeps it visible.
  const ring = dark ? strong : accentText;

  const tokens: Record<string, string> = {};
  const set = (name: string, color: Rgb) => (tokens[name] = toHex(color));
  set('--bg', background);
  set('--bg-sidebar', sidebar);
  set('--surface-1', surface);
  set('--surface-2', raised);
  set('--surface-3', high);
  set('--surface-overlay', overlay);
  set('--surface-sunken', below(0.27));
  set('--surface-inverse', text);
  tokens['--hover'] = wash(step.hover);
  tokens['--active'] = wash(step.active);
  tokens['--selected'] = wash(step.selected);
  tokens['--input-bg'] = dark ? wash(step.input) : toHex(mix(background, white, 0.5));
  tokens['--border'] = border ? toHex(border) : wash(step.border);
  tokens['--border-strong'] = border ? toHex(mix(border, text, 0.08)) : wash(step.strong);
  tokens['--border-hover'] = border ? toHex(mix(border, text, 0.2)) : wash(step.borderHover);

  set('--text', text);
  set('--text-prose', readable(over(level(step.prose)), [background], 4.5));
  set('--text-secondary', secondary);
  set('--text-muted', muted);
  set('--text-faint', faint);
  set('--text-quiet', quiet);
  set('--text-inverse', background);

  set('--accent', accent);
  set(
    '--accent-hover',
    fromOklch({ l: l + (dark ? 0.035 : -0.045), c: c * (dark ? 0.8 : 1.06), h }),
  );
  set('--accent-fg', inkOn(accent));
  set('--accent-strong', strong);
  set('--accent-text', accentText);
  set('--accent-text-hover', pointedText);
  tokens['--accent-soft'] = withAlpha(strong, dark ? 0.1 : 0.12);
  tokens['--accent-soft-hover'] = withAlpha(strong, dark ? 0.16 : 0.2);
  tokens['--accent-border'] = withAlpha(ring, dark ? 0.34 : 0.42);
  tokens['--focus-ring'] = withAlpha(ring, 0.7);
  tokens['--focus-glow'] = withAlpha(strong, dark ? 0.14 : 0.22);
  tokens['--selection'] = withAlpha(strong, 0.28);

  // Status colours stay theme.css's until the theme names its own or they stop being readable.
  const defaults = baseColors[base];
  const pages = [background, sidebar, surface];
  /** `color` as text on each of `onto`, and on a wash of itself over those of `under`. */
  const told = (color: Rgb, onto: Rgb[], under: Rgb[], alpha: number) => {
    let shown = color;
    // The wash goes with the colour, which that hardly moves again.
    for (let turn = 0; turn < 3; turn++)
      shown = readable(color, [...onto, ...washed(under, shown, alpha)], 4.5);
    return shown;
  };
  const status = (key: OtherColor, name: keyof typeof defaults) => {
    const chosen = own(key);
    const color = chosen ?? told(rgb(defaults[name]), [raised], pages, dark ? 0.12 : 0.1);
    const changed = !!chosen || toHex(color) !== defaults[name];
    if (changed) set(name, color);
    return { color, changed };
  };
  const success = status('success', '--success');
  const warning = status('warning', '--warning');
  const danger = status('danger', '--danger');
  const info = status('info', '--info');
  /**
   * The same in code, which stands on a ground of its own: each reads there, and neither ground says
   * anything of the other.
   */
  const coded = (key: OtherColor, name: keyof typeof defaults, alpha: number) => {
    const color = own(key, [code]) ?? told(rgb(defaults[name]), [], [code], alpha);
    return { color, changed: toHex(color) !== defaults[name] };
  };
  const added = coded('success', '--success', 0.1);
  const removed = coded('danger', '--danger', dark ? 0.1 : 0.08);
  const hunk = coded('info', '--info', dark ? 0.08 : 0.07);
  if (added.changed) {
    set('--code-success', added.color);
    tokens['--diff-add-bg'] = withAlpha(added.color, 0.1);
    const line = mix(added.color, text, dark ? 0.48 : 0.36);
    set('--diff-add-text', readable(line, washed([code], added.color, 0.1), 4.5));
  }
  if (removed.changed) {
    set('--code-danger', removed.color);
    tokens['--diff-remove-bg'] = withAlpha(removed.color, dark ? 0.1 : 0.08);
    const lost = washed([code], removed.color, dark ? 0.1 : 0.08);
    set('--diff-remove-text', readable(mix(removed.color, text, dark ? 0.5 : 0.3), lost, 4.5));
    set('--syntax-deletion', readable(removed.color, lost, 4.5));
  }
  if (hunk.changed) {
    tokens['--diff-hunk-bg'] = withAlpha(hunk.color, dark ? 0.08 : 0.07);
    const line = washed([code], hunk.color, dark ? 0.08 : 0.07);
    set('--diff-hunk-text', readable(mix(hunk.color, text, 0.3), line, 4.5));
  }
  // A limit's pace has the colors of the statuses. It is told in small words too, so they read as well
  // as any text does, also in the row one points at.
  const lit = mix(overlay, text, line(step.active));
  const pace = (name: keyof typeof defaults, status: { color: Rgb; changed: boolean }) => {
    const usual = status.changed ? status.color : rgb(defaults[name]);
    const color = readable(usual, [...grounds, lit], 4.5);
    if (toHex(color) !== defaults[name]) set(name, color);
  };
  pace('--pace-good', success);
  pace('--pace-steady', info);
  pace('--pace-watch', warning);
  pace('--pace-danger', danger);
  if (success.changed) {
    tokens['--success-soft'] = withAlpha(success.color, dark ? 0.12 : 0.1);
  }
  if (warning.changed) {
    tokens['--warning-soft'] = withAlpha(warning.color, dark ? 0.12 : 0.1);
    tokens['--warning-border'] = withAlpha(warning.color, dark ? 0.3 : 0.32);
  }
  // What Ctrl+F finds in a chat, and the match its reader is at, under text that stays readable.
  const found = warning.changed ? warning.color : rgb(dark ? '#f2bd6b' : '#d97706');
  let share = 0.5;
  while (share > 0.25 && contrast(text, mix(background, found, share)) < 4.5) share -= 0.05;
  tokens['--find-match'] = withAlpha(found, share * 0.4);
  tokens['--find-current'] = withAlpha(found, share);
  if (danger.changed) {
    tokens['--danger-soft'] = withAlpha(danger.color, dark ? 0.11 : 0.08);
    tokens['--danger-border'] = withAlpha(danger.color, dark ? 0.32 : 0.3);
    // A filled button under white text.
    const solid = readable(danger.color, [white], 4.5);
    set('--danger-solid', solid);
    const tone = toOklch(solid);
    // Darker as it is pointed at, in the dark too: its text reads by no more than it needs.
    set('--danger-solid-hover', fromOklch({ ...tone, l: tone.l - 0.05 }));
  }
  if (info.changed) {
    tokens['--info-soft'] = withAlpha(info.color, dark ? 0.12 : 0.1);
  }

  set('--pace-muted', readable(over(level(step.paceMuted)), [background], 3));
  tokens['--meter-track'] = wash(step.track);
  tokens['--meter-unmeasured'] = wash(step.unmeasured);
  tokens['--quota-share-stripe'] = withAlpha(dark ? below(0.16) : background, dark ? 0.6 : 0.68);
  // What a reply's time went to: the model and its commands.
  const spent = (key: OtherColor, name: '--time-model' | '--time-work') => {
    const color = own(key) ?? rgb(defaults[name]);
    if (toHex(color) !== defaults[name]) set(name, color);
    return toHex(color);
  };
  const model = spent('model', '--time-model');
  const commands = spent('commands', '--time-work');
  set('--time-overhead', over(step.overhead));
  set('--time-unknown', over(step.unknown));
  set('--chart-rest', over(step.rest));
  set('--chart-even', over(step.even));

  set('--code-bg', code);
  tokens['--code-inline-bg'] = wash(step.inlineCode);
  // Code stands on its own ground, and in a change on the washes of what was added and taken out.
  const lines = [
    code,
    mix(code, added.color, 0.1),
    mix(code, removed.color, dark ? 0.1 : 0.08),
    mix(code, hunk.color, dark ? 0.08 : 0.07),
  ];
  set('--code-text', readable(over(level(step.codeText)), lines, 4.5));
  const comment = own('comment', [code]) ?? readable(over(level(step.comment)), lines, 4.5);
  set('--syntax-comment', comment);
  const syntax = (key: OtherColor, name: keyof typeof defaults) => {
    const color = own(key, [code]) ?? readable(rgb(defaults[name]), lines, 4.5);
    if (toHex(color) !== defaults[name]) set(name, color);
    return toHex(color);
  };
  const keyword = syntax('keyword', '--syntax-keyword');
  const string = syntax('string', '--syntax-string');
  const number = syntax('number', '--syntax-number');
  const title = syntax('title', '--syntax-title');
  const type = syntax('type', '--syntax-type');

  tokens['--scrollbar'] = wash(step.scrollbar);
  tokens['--scrollbar-hover'] = wash(step.scrollbarHover);
  const bubble = colors.bubble ? rgb(colors.bubble) : raised;
  if (colors.bubble) {
    set('--bubble-bg', bubble);
    set('--bubble-text', contrast(text, bubble) >= 4.5 ? text : inkOn(bubble));
    tokens['--bubble-border'] = withAlpha(contrast(white, bubble) > 4.5 ? white : black, 0.1);
  }

  // A chart's first series is the accent. The series it looks like takes the accent theme.css
  // gives the first one, so six series stay six colours.
  set('--viz-1', strong);
  const series = (['--viz-2', '--viz-3', '--viz-4', '--viz-5', '--viz-6'] as const).map((name) => ({
    name,
    apart: difference(strong, rgb(defaults[name])),
  }));
  const nearest = series.reduce((a, b) => (b.apart < a.apart ? b : a));
  if (nearest.apart < difference(strong, rgb(defaults['--viz-1'])) && nearest.apart < 0.1)
    tokens[nearest.name] = defaults['--viz-1'];

  return {
    base,
    tokens,
    shown: {
      accent: toHex(accent),
      background: toHex(background),
      text: toHex(text),
      sidebar: toHex(sidebar),
      surface: toHex(surface),
      border: border ? toHex(border) : toHex(mix(background, text, line(step.border))),
      bubble: toHex(bubble),
      secondary: toHex(secondary),
      muted: toHex(muted),
      success: toHex(success.color),
      warning: toHex(warning.color),
      danger: toHex(danger.color),
      info: toHex(info.color),
      code: toHex(code),
      keyword,
      string,
      number,
      title,
      type,
      comment: toHex(comment),
      model,
      commands,
    },
  };
}

/** A theme's look, with theme.css's own for the two themes it holds whole. */
export function lookOf(theme: Theme): ThemeLook {
  const look = themeLook(theme);
  return theme.id === sheetTheme[theme.mode] ? { ...look, tokens: {} } : look;
}

// What follows the background, and what follows the text, when those change.
const follows: Partial<Record<ColorKey, OtherColor[]>> = {
  background: ['sidebar', 'surface', 'border', 'code'],
  text: ['secondary', 'muted'],
};

/**
 * The theme's colours with one changed, or an optional one given back to the main colours
 * (`undefined`). Changing the background or the text lets go of the colours that came with the
 * built-in theme to suit the old one, and keeps the ones the user picked; giving the theme its
 * first background or text again brings them back.
 */
export function withColor(theme: Theme, key: ColorKey, value: string | undefined): ThemeColors {
  const colors = { ...theme.colors };
  if (value) colors[key] = value;
  else if ((otherColors as readonly string[]).includes(key)) delete colors[key as OtherColor];
  const origin = presetTheme(theme.from ?? theme.id)?.colors;
  if (value && origin)
    for (const other of follows[key] ?? []) {
      if (value === origin[key]) colors[other] ??= origin[other];
      else if (colors[other] === origin[other]) delete colors[other];
    }
  return named(colors);
}
