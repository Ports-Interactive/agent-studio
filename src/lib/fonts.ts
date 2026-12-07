// The fonts Settings → Appearance offers: the app's own, the ones bundled beside it (fonts.css),
// the system's, and the ones installed on this device. A chosen font is kept as its family name,
// '' for the app's own, or one of the system keywords below.

export type TextRole = 'interface' | 'chat' | 'code';
/** A font of this device, and whether its letters all have one width. */
export type InstalledFont = { family: string; mono: boolean };
export type FontChoice = { family: string; name: string };

const bundled: (FontChoice & { mono?: boolean })[] = [
  { family: 'Inter Variable', name: 'Inter' },
  { family: 'Atkinson Hyperlegible Next Variable', name: 'Atkinson Hyperlegible' },
  { family: 'OpenDyslexic', name: 'OpenDyslexic' },
  { family: 'Source Serif 4 Variable', name: 'Source Serif' },
  { family: 'JetBrains Mono Variable', name: 'JetBrains Mono', mono: true },
  { family: 'Fira Code Variable', name: 'Fira Code', mono: true },
];
export const bundledFamilies = bundled.map(({ family }) => family);

/** The fonts every system has, by the name a choice of them is kept under. */
const system = {
  system: {
    name: 'System',
    text: "ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif",
    code: "ui-monospace, 'Cascadia Code', 'SF Mono', Menlo, Consolas, monospace",
  },
  serif: {
    name: 'System serif',
    text: "ui-serif, 'Iowan Old Style', Georgia, Cambria, 'Times New Roman', serif",
    code: undefined,
  },
} as const;
const isSystem = (family: string): family is keyof typeof system => Object.hasOwn(system, family);

/** The app's own font for each kind of text; chat text follows the interface's. */
const own: Record<TextRole, string> = { interface: 'Geist', chat: '', code: 'Geist Mono' };

/** A family name as CSS writes one. */
const quoted = (family: string) =>
  `"${family.replace(/[\u0000-\u001f\u007f]+/g, ' ').replace(/["\\]/g, '\\$&')}"`;

/** What a chosen font is as a CSS `font-family`, with what shows the letters it lacks. */
export function fontStack(family: string, role: TextRole): string {
  if (isSystem(family))
    return system[family][role === 'code' ? 'code' : 'text'] ?? system.system.code;
  const own =
    role === 'chat'
      ? 'var(--font-sans)'
      : role === 'code'
        ? `'Geist Mono Variable', ${system.system.code}`
        : `'Geist Variable', ${system.system.text}`;
  return family ? `${quoted(family)}, ${own}` : own;
}

/** A chosen font as its picker names it. */
export function fontName(family: string, role: TextRole): string {
  if (!family) return own[role] || 'Same as interface';
  return isSystem(family)
    ? system[family].name
    : (bundled.find((font) => font.family === family)?.name ?? family);
}

/**
 * The fonts to choose from for one kind of text: the app's own, the system's, the bundled ones,
 * then this device's by name. Code lists only fonts whose letters have one width.
 */
export function fontChoices(role: TextRole, installed: InstalledFont[]): FontChoice[] {
  const code = role === 'code';
  const choices: FontChoice[] = [
    { family: '', name: fontName('', role) },
    { family: 'system', name: system.system.name },
    ...(code ? [] : [{ family: 'serif', name: system.serif.name }]),
    ...bundled.filter((font) => !!font.mono === code).map(({ family, name }) => ({ family, name })),
  ];
  // A bundled font that is installed too, under either of its names, is one choice.
  const listed = new Set(
    choices.flatMap(({ family, name }) => [family, name].map((each) => each.toLocaleLowerCase())),
  );
  const others = installed
    .filter(({ family, mono }) => (mono || !code) && !listed.has(family.toLocaleLowerCase()))
    .map(({ family }) => ({ family, name: family }));
  const unique = new Map(others.map((font) => [font.name.toLocaleLowerCase(), font]));
  return [...choices, ...[...unique.values()].sort((a, b) => a.name.localeCompare(b.name))];
}

// Families worth looking for where a page cannot list what is installed, as in a browser: the
// ones Windows, macOS, iOS, Android and Linux bring, and ones people often add.
const familiar: InstalledFont[] = [
  ...[
    'Aptos',
    'Arial',
    'Avenir Next',
    'Bahnschrift',
    'Baskerville',
    'Calibri',
    'Cambria',
    'Candara',
    'Cantarell',
    'Charter',
    'Constantia',
    'Corbel',
    'DejaVu Sans',
    'DejaVu Serif',
    'Fira Sans',
    'Futura',
    'Georgia',
    'Gill Sans',
    'Helvetica Neue',
    'Hoefler Text',
    'IBM Plex Sans',
    'Iowan Old Style',
    'Lato',
    'Liberation Sans',
    'Liberation Serif',
    'New York',
    'Noto Sans',
    'Noto Serif',
    'Open Sans',
    'Optima',
    'Palatino',
    'Palatino Linotype',
    'Roboto',
    'SF Pro',
    'Segoe UI',
    'Segoe UI Variable',
    'Seravek',
    'Sitka',
    'Tahoma',
    'Times New Roman',
    'Trebuchet MS',
    'Ubuntu',
    'Verdana',
  ].map((family) => ({ family, mono: false })),
  ...[
    'Andale Mono',
    'Cascadia Code',
    'Cascadia Mono',
    'Consolas',
    'Courier New',
    'DejaVu Sans Mono',
    'Droid Sans Mono',
    'Hack',
    'IBM Plex Mono',
    'Inconsolata',
    'Iosevka',
    'Liberation Mono',
    'Lucida Console',
    'Menlo',
    'Monaco',
    'Noto Sans Mono',
    'PT Mono',
    'Roboto Mono',
    'SF Mono',
    'Source Code Pro',
    'Ubuntu Mono',
    'Victor Mono',
  ].map((family) => ({ family, mono: true })),
];

/**
 * Whether this device has a font, told by text measuring differently in it than in the one that
 * would show instead. `width` measures a sample in a CSS `font-family`.
 */
export const hasFont = (family: string, width: (family: string) => number) =>
  ['monospace', 'serif', 'sans-serif'].some(
    (other) => width(`${quoted(family)}, ${other}`) !== width(other),
  );
/** The familiar fonts this device has. */
export const measuredFonts = (width: (family: string) => number): InstalledFont[] =>
  familiar.filter(({ family }) => hasFont(family, width));

let canvas: CanvasRenderingContext2D | null | undefined;
/** Measures with a canvas, whose text uses the fonts the page would. */
export function measureText(): (family: string) => number {
  const context = (canvas ??= document.createElement('canvas').getContext('2d'));
  const widths = new Map<string, number>();
  return (family) => {
    if (!context) return 0;
    const known = widths.get(family);
    if (known !== undefined) return known;
    context.font = `72px ${family}`;
    const { width } = context.measureText('mmMwWLliI10Oo&@');
    widths.set(family, width);
    return width;
  };
}
