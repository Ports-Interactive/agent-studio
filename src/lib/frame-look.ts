// What a page in a frame, a visual in a chat or a screen, takes from Settings → Appearance: the
// theme's colours, the fonts and the corners, written into the page, and the size of its text, as
// the scale of its whole frame, so that the sizes a page gives itself grow with it. The two looks
// theme.css holds write nothing: the pages hold them themselves (visualizations.ts, screens.ts).
import atkinson from '@fontsource-variable/atkinson-hyperlegible-next/files/atkinson-hyperlegible-next-latin-wght-normal.woff2?url';
import geistMono from '@fontsource-variable/geist-mono/files/geist-mono-latin-wght-normal.woff2?url';
import firaCode from '@fontsource-variable/fira-code/files/fira-code-latin-wght-normal.woff2?url';
import inter from '@fontsource-variable/inter/files/inter-latin-wght-normal.woff2?url';
import jetbrainsMono from '@fontsource-variable/jetbrains-mono/files/jetbrains-mono-latin-wght-normal.woff2?url';
import sourceSerif from '@fontsource-variable/source-serif-4/files/source-serif-4-latin-wght-normal.woff2?url';
import dyslexic from '@fontsource/opendyslexic/files/opendyslexic-latin-400-normal.woff2?url';
import dyslexicBold from '@fontsource/opendyslexic/files/opendyslexic-latin-700-normal.woff2?url';
import { defaultAppearance, type AppearanceSettings } from './appearance-settings';
import { inkOn, mix, parseColor, toHex } from './colors';
import { fontStack } from './fonts';
import { kitHead, kitVariables, usesKit, type KitLook, type OwnLook } from './kit';
import { baseColors, type ThemeLook, type ThemeMode } from './themes';

/** How a page in a frame shows: theme.css's dark or light look, and what is written over it. */
export type FrameLook = {
  theme: ThemeMode;
  /** The variables of a theme other than the two of theme.css, in place of theirs. */
  colors?: string;
  /** Rules after the page's defaults and before its own. */
  rules?: string;
  /** What a page made with the kit starts with, before those (kit.ts). */
  kit?: string;
};
/** A visual belongs to the chat's text, and a screen is a page of the interface. */
export type FrameKind = 'visual' | 'screen';

/** The variables a page finds, or nothing for a look theme.css holds. */
export function frameColors({ base, tokens }: ThemeLook): string | undefined {
  if (!tokens['--bg']) return;
  const defaults: Record<string, string> = baseColors[base];
  const color = (token: string) => tokens[token] ?? defaults[token];
  // Opaque, so that lines crossing in a chart stay even.
  const opacity = /\/ ([\d.]+)\)$/.exec(tokens['--border-strong'])?.[1];
  const line = opacity
    ? toHex(mix(parseColor(tokens['--bg'])!, parseColor(tokens['--text'])!, Number(opacity)))
    : tokens['--border-strong'];
  return Object.entries({
    'color-scheme': base,
    '--foreground': tokens['--text-prose'],
    '--heading': tokens['--text'],
    '--card': tokens['--surface-2'],
    '--muted-foreground': tokens['--text-muted'],
    '--border': line,
    '--primary': color('--viz-1'),
    '--primary-foreground': toHex(inkOn(parseColor(color('--viz-1'))!)),
    ...Object.fromEntries(
      [1, 2, 3, 4, 5, 6].map((n) => [`--viz-series-${n}`, color(`--viz-${n}`)]),
    ),
  })
    .map(([name, value]) => `${name}:${value}`)
    .join(';');
}

const pixels = (value: number) => `${Number(value.toFixed(2))}px`;
/** The font of a page's text: chat text follows the interface's until it has its own. */
const textFont = ({ fonts }: AppearanceSettings, kind: FrameKind) =>
  (kind === 'visual' && fonts.chat) || fonts.interface;

/** What the fonts, spacing and corners write into a page, the fonts' files apart. */
export function frameRules(settings: AppearanceSettings, kind: FrameKind, own?: OwnLook): string {
  const { fonts, corners, lineSpacing } = settings;
  const text = textFont(settings, kind);
  // A family can have any name, and these rules stand in a style element.
  const stack = (family: string, role: 'interface' | 'code') =>
    fontStack(family, role).replace(/</g, '\\3c ');
  const rules: string[] = [];
  if (text) rules.push(`body{font-family:${stack(text, 'interface')}}`);
  if (kind === 'visual' && lineSpacing !== defaultAppearance.lineSpacing)
    rules.push(`body{line-height:${lineSpacing}}`);
  if (fonts.code) rules.push(`code,pre,kbd,samp{font-family:${stack(fonts.code, 'code')}}`);
  if (!settings.ligatures) rules.push('code,pre,kbd,samp{font-variant-ligatures:none}');
  if (own?.pixels)
    // Corners go in a step of two of the look's pixels, as its own do.
    rules.push(
      'button,input,select,textarea,.btn,.card,pre{border-radius:2.67px;corner-shape:notch}',
    );
  else if (corners !== defaultAppearance.corners)
    rules.push(
      kind === 'visual'
        ? `button,input,select,textarea,.btn{border-radius:${pixels(8 * corners)}}.card{border-radius:${pixels(10 * corners)}}`
        : `button,input,select,textarea{border-radius:${pixels(8 * corners)}}`,
    );
  return rules.join('');
}

/** The files of a family's letters, each with the weights it has. */
type Faces = Record<string, [url: string, weight: string][]>;
/** A frame reaches no file of the app, so a bundled font goes into its page as data. */
const files: Faces = {
  'Inter Variable': [[inter, '100 900']],
  'Atkinson Hyperlegible Next Variable': [[atkinson, '200 800']],
  OpenDyslexic: [
    [dyslexic, '400'],
    [dyslexicBold, '700'],
  ],
  'Source Serif 4 Variable': [[sourceSerif, '200 900']],
  'JetBrains Mono Variable': [[jetbrainsMono, '100 800']],
  'Fira Code Variable': [[firaCode, '300 700']],
};
export const framedFamilies = Object.keys(files);
/** The app's own code font, which only a page made with the kit has as data. */
const ownCode = 'Geist Mono Variable';

/** What a window with an arrangement of its own brings to its pages: letters, and how pixels look. */
type Brought = { fonts: Faces; pixels: { rules: string; icons: Record<string, string> } };
let brought: Brought = { fonts: {}, pixels: { rules: '', icons: {} } };
export const bring = (more: Brought) => (brought = more);
const facesOf = (family: string) =>
  family === ownCode
    ? ([[geistMono, '100 900']] satisfies Faces[string])
    : [files, brought.fonts].find((some) => Object.hasOwn(some, family))?.[family];

async function asData(url: string): Promise<string> {
  const response = await fetch(url);
  if (!response.ok) throw new Error('A font could not be read.');
  const file = new Blob([await response.arrayBuffer()], { type: 'font/woff2' });
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as string);
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
}
const read = new Map<string, Promise<string>>();
function faces(family: string): Promise<string> {
  const known = read.get(family);
  if (known) return known;
  const reading = Promise.all(
    facesOf(family)!.map(
      async ([url, weight]) =>
        `@font-face{font-family:"${family}";font-weight:${weight};font-display:swap;src:url("${await asData(url)}") format("woff2")}`,
    ),
  )
    .then((rules) => rules.join(''))
    .catch(() => {
      // The page shows the font after it in the list, and the next one tries again.
      read.delete(family);
      return '';
    });
  read.set(family, reading);
  return reading;
}

/** Changes whenever a page would look different, its size apart. */
export const frameKey = (shown: KitLook, kind: FrameKind, source = '') =>
  `${shown.look.base} ${frameColors(shown.look) ?? ''} ${frameRules(shown.settings, kind, shown.own)} ${
    usesKit(source) ? kitVariables(shown, kind) : ''
  }`;

/** The look the page `source` opens with, once the fonts it needs were read. */
export async function frameLook(shown: KitLook, kind: FrameKind, source = ''): Promise<FrameLook> {
  const { look, settings, own } = shown;
  const { interface: letters, code } = settings.fonts;
  const made = usesKit(source);
  const fonts = new Set([textFont(settings, kind), code]);
  if (made) {
    fonts.add(letters);
    if (!code && /k-log|kit\.log|<(code|pre|kbd|samp)\b/.test(source)) fonts.add(ownCode);
  }
  const bundled = [...fonts].filter((family) => facesOf(family));
  const rules = [
    ...(await Promise.all(bundled.map(faces))),
    frameRules(settings, kind, own),
    ...(made ? [`:root{${kitVariables(shown, kind)}}`] : []),
    ...(made && own?.pixels ? [brought.pixels.rules] : []),
  ].join('');
  const colors = frameColors(look);
  return {
    theme: look.base,
    ...(colors ? { colors } : {}),
    ...(rules ? { rules } : {}),
    ...(made ? { kit: await kitHead(source, brought.pixels.icons) } : {}),
  };
}

/**
 * The styles of a frame that shows its page `scale` times as large as the page was written, as
 * wide as its parent and, to `fill` it, as high.
 */
export function frameBox(scale: number, fill = false) {
  if (scale === 1) return '';
  const share = `${100 / scale}%`;
  return `width:${share};${fill ? `height:${share};` : ''}transform:scale(${scale});transform-origin:0 0`;
}
