// What Settings → Appearance keeps on this device beside Dark, Light or System, and the design
// tokens (theme.css) it becomes. Only what differs from the app's own look is written, so a later
// release's look reaches whoever left it alone. See docs/standards/design-system.md.
import { z } from 'zod';
import { fontStack, type TextRole } from './fonts';
import {
  defaultTheme,
  lookOf,
  ownThemeSchema,
  presets,
  presetTheme,
  withColor,
  type ColorKey,
  type Theme,
  type ThemeLook,
  type ThemeMode,
} from './themes';

export type AppearanceSettings = {
  /** The theme each appearance shows: a built-in one's id, or one of the user's own. */
  themes: Record<ThemeMode, string>;
  /** The user's own themes, the newest last. */
  own: Theme[];
  /** The font of each kind of text, as fonts.ts names them; '' is the app's own. */
  fonts: Record<TextRole, string>;
  /** Text sizes in pixels. */
  sizes: Record<TextRole, number>;
  /** The height of a line of chat text, in its own size. */
  lineSpacing: number;
  /** Whether a code font joins characters such as => and != into one sign. */
  ligatures: boolean;
  /** How wide a chat's messages get in pixels, or 0 for the whole window. */
  chatWidth: number;
  /** How round corners are, 1 as theme.css draws them. */
  corners: number;
  /** How large the desktop window shows everything, 1 as the display does. */
  zoom: number;
  /** Whether the sidebar's marks of agents at work move and messages between them travel. */
  sidebarMotion: boolean;
  /** How the desktop sidebar shows this computer's CPU, memory and GPU (ResourceTracker.svelte). */
  resourceMeters: ResourceMeters;
  /** What the sidebar lists under a row (src/lib/subchats.ts). */
  subchats: SubchatsShown;
  /** How grey the names of the chats get that work by themselves (row-stand.ts). */
  atWork: AtWork;
  /** Whether the icons of those chats fade too. */
  fadedIcons: boolean;
  /** Whether a chat's row has the colour of its mark while that is about its user. */
  colouredRows: boolean;
};

/**
 * How grey the sidebar's names get while their chats work, white being the ones whose turn is their
 * user's (requested 2026-12-27: "A lot by default (but customizable)"), or not at all.
 */
export const greysAtWork = ['off', 'little', 'medium', 'lot'] as const;
export type AtWork = (typeof greysAtWork)[number];

/**
 * What the sidebar lists under a row (requested 2026-12-20: "have a option to disable this (keep as
 * is today) or to show only sub-workflows (so don't show for subagents)"): the sub-agents a chat
 * runs, the chats its agent started and the chats of the workflows it started, as it does unless
 * told otherwise, those chats alone (`workflows`, its name from before agents started chats), or
 * nothing, each chat an agent started then having a row of its own.
 */
export const subchatsChoices = ['all', 'workflows', 'off'] as const;
export type SubchatsShown = (typeof subchatsChoices)[number];

/**
 * The sidebar's CPU, memory and GPU: a row of bars of their own above its buttons, three level
 * meters among the buttons, as it shows them unless told otherwise (requested 2026-12-16: "Show the
 * compacted version by default"), a button alone that opens their details, or nothing, which reads
 * nothing.
 */
export const resourceMeterStyles = ['bars', 'compact', 'button', 'off'] as const;
export type ResourceMeters = (typeof resourceMeterStyles)[number];

export const textRoles: TextRole[] = ['interface', 'chat', 'code'];
/** Each kind of text's usual size, as theme.css has it, and the sizes the interface holds. */
export const textSizes: Record<TextRole, { usual: number; least: number; most: number }> = {
  interface: { usual: 13, least: 11, most: 20 },
  chat: { usual: 14, least: 11, most: 28 },
  code: { usual: 12.5, least: 9, most: 24 },
};
/** The steps Ctrl and + or - take, as browsers step. */
export const zoomSteps = [0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3];

export const defaultAppearance: AppearanceSettings = {
  themes: defaultTheme,
  own: [],
  fonts: { interface: '', chat: '', code: '' },
  sizes: {
    interface: textSizes.interface.usual,
    chat: textSizes.chat.usual,
    code: textSizes.code.usual,
  },
  lineSpacing: 1.7,
  ligatures: true,
  chatWidth: 820,
  corners: 1,
  zoom: 1,
  sidebarMotion: true,
  resourceMeters: 'compact',
  subchats: 'all',
  atWork: 'lot',
  fadedIcons: true,
  colouredRows: true,
};

const number = (least: number, most: number) =>
  z.number().transform((value) => Math.min(most, Math.max(least, value)));
// Each value stands on its own: one this release cannot read is the app's own look again.
const usual = <T>(schema: z.ZodType<T>, value: T) => schema.catch(value);
const perRole = <T>(value: (role: TextRole) => z.ZodType<T>) =>
  z.object({ interface: value('interface'), chat: value('chat'), code: value('code') });
const savedSchema = z.object({
  themes: z
    .object({
      dark: usual(z.string(), defaultTheme.dark),
      light: usual(z.string(), defaultTheme.light),
    })
    .catch(defaultTheme),
  own: z
    .array(z.unknown())
    .catch([])
    .transform((themes) => {
      const seen = new Set<string>();
      return themes.flatMap((value) => {
        const theme = ownThemeSchema.safeParse(value);
        if (!theme.success || seen.has(theme.data.id) || presetTheme(theme.data.id)) return [];
        seen.add(theme.data.id);
        return [theme.data as Theme];
      });
    }),
  fonts: perRole(() => usual(z.string(), '')).catch(defaultAppearance.fonts),
  sizes: perRole((role) =>
    usual(number(textSizes[role].least, textSizes[role].most), textSizes[role].usual),
  ).catch(defaultAppearance.sizes),
  lineSpacing: usual(number(1.2, 2.4), defaultAppearance.lineSpacing),
  ligatures: usual(z.boolean(), defaultAppearance.ligatures),
  chatWidth: usual(number(0, 10_000), defaultAppearance.chatWidth),
  corners: usual(number(0, 2), defaultAppearance.corners),
  zoom: usual(number(zoomSteps[0], zoomSteps.at(-1)!), defaultAppearance.zoom),
  sidebarMotion: usual(z.boolean(), defaultAppearance.sidebarMotion),
  resourceMeters: usual(z.enum(resourceMeterStyles), defaultAppearance.resourceMeters),
  subchats: usual(z.enum(subchatsChoices), defaultAppearance.subchats),
  atWork: usual(z.enum(greysAtWork), defaultAppearance.atWork),
  fadedIcons: usual(z.boolean(), defaultAppearance.fadedIcons),
  colouredRows: usual(z.boolean(), defaultAppearance.colouredRows),
});

/** The settings a device saved, with the app's own look for whatever it did not or cannot say. */
export function readAppearance(text: string | null): AppearanceSettings {
  let saved: unknown;
  try {
    saved = JSON.parse(text ?? '');
  } catch {
    // Nothing saved, or not by this app.
  }
  const object = saved && typeof saved === 'object' && !Array.isArray(saved) ? saved : {};
  const settings = savedSchema.parse(object);
  // A theme that is gone gives its place back.
  for (const mode of ['dark', 'light'] as const)
    if (themeFor(settings, mode).id !== settings.themes[mode])
      settings.themes[mode] = defaultTheme[mode];
  return settings;
}

const same = (one: unknown, other: unknown) => JSON.stringify(one) === JSON.stringify(other);
/** What differs from the app's own look, the only part that is saved. */
export function changedAppearance(settings: AppearanceSettings): Partial<AppearanceSettings> {
  const changed = (value: object, usual: object) =>
    Object.fromEntries(
      Object.entries(value).filter(([key, each]) => !same(each, usual[key as keyof typeof usual])),
    );
  return Object.fromEntries(
    Object.entries(settings).flatMap(([key, value]) => {
      const usual = defaultAppearance[key as keyof AppearanceSettings];
      if (same(value, usual)) return [];
      return [
        [
          key,
          usual instanceof Object && !Array.isArray(usual)
            ? changed(value as object, usual)
            : value,
        ],
      ];
    }),
  );
}
/** The settings as text to save, or nothing when the look is the app's own. */
export function appearanceText(settings: AppearanceSettings): string | undefined {
  const changed = changedAppearance(settings);
  return Object.keys(changed).length ? JSON.stringify({ version: 1, ...changed }) : undefined;
}

/** The theme an appearance shows. */
export const themeFor = (
  settings: Pick<AppearanceSettings, 'themes' | 'own'>,
  mode: ThemeMode,
): Theme => {
  const id = settings.themes[mode];
  const theme = settings.own.find((each) => each.id === id) ?? presetTheme(id);
  return theme?.mode === mode ? theme : presetTheme(defaultTheme[mode])!;
};
export const isOwn = (settings: Pick<AppearanceSettings, 'own'>, id: string) =>
  settings.own.some((theme) => theme.id === id);

const freeName = (own: Theme[], name: string) => {
  const taken = new Set([...presets, ...own].map((theme) => theme.name));
  let free = name;
  for (let count = 2; taken.has(free); count++) free = `${name} ${count}`;
  return free;
};
const chosen = (settings: AppearanceSettings, theme: Theme): AppearanceSettings => ({
  ...settings,
  own: [...settings.own, theme],
  themes: { ...settings.themes, [theme.mode]: theme.id },
});

/** Adds a theme of the user's own and shows it. */
export const addTheme = (
  settings: AppearanceSettings,
  theme: Omit<Theme, 'id'>,
  id: string,
): AppearanceSettings =>
  chosen(settings, { ...theme, id, name: freeName(settings.own, theme.name) });

/** Adds a copy of the theme an appearance shows, which takes its place. */
export function copyTheme(
  settings: AppearanceSettings,
  mode: ThemeMode,
  id: string,
): AppearanceSettings {
  const theme = themeFor(settings, mode);
  // A copy of a copy is numbered, never Nord copy copy; a year in a name stays.
  const name = isOwn(settings, theme.id)
    ? theme.name.replace(/ \d{1,2}$/, '')
    : `${theme.name} copy`;
  const from = presetTheme(theme.id)?.id ?? theme.from;
  return chosen(settings, {
    ...theme,
    id,
    name: freeName(settings.own, name),
    ...(from ? { from } : {}),
  });
}

/**
 * Changes the theme an appearance shows: one of the user's own in place, a built-in one as a copy
 * of the user's (`id`), so the built-in themes stay as they are.
 */
export function editTheme(
  settings: AppearanceSettings,
  mode: ThemeMode,
  change: Partial<Pick<Theme, 'name' | 'contrast'>> & { color?: [ColorKey, string | undefined] },
  id: string,
): AppearanceSettings {
  const current = themeFor(settings, mode);
  const mine = isOwn(settings, current.id) ? settings : copyTheme(settings, mode, id);
  const theme = themeFor(mine, mode);
  const { color, contrast = theme.contrast, name = theme.name } = change;
  const { contrast: _, ...rest } = theme;
  const edited: Theme = {
    ...rest,
    name,
    colors: color ? withColor(theme, ...color) : theme.colors,
    ...(contrast ? { contrast } : {}),
  };
  return { ...mine, own: mine.own.map((each) => (each.id === theme.id ? edited : each)) };
}

/** Removes one of the user's own themes; what showed it shows the theme it began as again. */
export function removeTheme(settings: AppearanceSettings, id: string): AppearanceSettings {
  const theme = settings.own.find((each) => each.id === id);
  if (!theme) return settings;
  const origin = presetTheme(theme.from);
  const next = origin?.mode === theme.mode ? origin.id : defaultTheme[theme.mode];
  return {
    ...settings,
    own: settings.own.filter((each) => each.id !== id),
    themes:
      settings.themes[theme.mode] === id
        ? { ...settings.themes, [theme.mode]: next }
        : settings.themes,
  };
}

/** Exact enough that a size times its scale is a whole pixel again, as 14px × 18/14. */
const written = (value: number) => String(Number(value.toFixed(8)));
/** The tokens everything but the theme writes over theme.css. */
export function settingTokens(settings: AppearanceSettings): Record<string, string> {
  const { fonts, sizes } = settings;
  const tokens: Record<string, string> = {};
  if (fonts.interface) tokens['--font-sans'] = fontStack(fonts.interface, 'interface');
  if (fonts.chat) tokens['--chat-font'] = fontStack(fonts.chat, 'chat');
  if (fonts.code) tokens['--font-mono'] = fontStack(fonts.code, 'code');
  // Geist has the weights the app uses; another font may lack its bold or italic, which the
  // engine then draws from the regular one.
  if (fonts.interface || fonts.chat || fonts.code) tokens['--font-synthesis'] = 'weight style';
  const differs = (key: 'lineSpacing' | 'chatWidth' | 'corners') =>
    settings[key] !== defaultAppearance[key];
  if (sizes.interface !== textSizes.interface.usual)
    tokens['--text-scale'] = written(sizes.interface / textSizes.interface.usual);
  if (sizes.chat !== textSizes.chat.usual)
    tokens['--chat-scale'] = written(sizes.chat / textSizes.chat.usual);
  if (sizes.code !== textSizes.code.usual)
    tokens['--code-scale'] = written(sizes.code / textSizes.code.usual);
  if (differs('lineSpacing')) tokens['--leading-prose'] = written(settings.lineSpacing);
  if (!settings.ligatures) tokens['--code-ligatures'] = 'none';
  if (differs('chatWidth'))
    tokens['--chat-width'] = settings.chatWidth ? `${written(settings.chatWidth)}px` : '100vw';
  if (differs('corners')) tokens['--radius-scale'] = written(settings.corners);
  return tokens;
}

/** Everything an appearance writes over theme.css, and which of its looks it writes over. */
export function appearanceLook(settings: AppearanceSettings, mode: ThemeMode): ThemeLook {
  const look = lookOf(themeFor(settings, mode));
  return { ...look, tokens: { ...look.tokens, ...settingTokens(settings) } };
}

/** What the script in app.html shows before the app has loaded: each appearance's background. */
export function openingLooks(settings: AppearanceSettings): string {
  const opening = (mode: ThemeMode) => {
    const { base, shown } = appearanceLook(settings, mode);
    return [base, shown.background];
  };
  return JSON.stringify({ dark: opening('dark'), light: opening('light') });
}
