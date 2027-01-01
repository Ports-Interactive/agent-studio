// What Settings → Appearance keeps on this device beside Dark, Light or System, and the design
// tokens (theme.css) it becomes. Only what differs from the app's own look is written, so a later
// release's look reaches whoever left it alone. See docs/standards/design-system.md.
import { z } from 'zod';
import { fontStack, type TextRole } from './fonts';
import {
  firstWays,
  readOwnRows,
  readWays,
  same,
  waysBefore,
  waysThere,
  withNamesOf,
  withOwnRows,
  type OwnRows,
  type RowWays,
} from './row-ways';
import {
  defaultTheme,
  lookOf,
  ownThemeSchema,
  presets,
  presetTheme,
  sheetTheme,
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
  /** How the sidebar's chats look while they work, once they ended and after they were read. */
  rows: RowWays;
  /** What of that the user made last by themselves, there to go back to from a template. */
  ownRows: OwnRows;
};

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
  rows: firstWays,
  ownRows: {},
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
});

const isObject = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value);
/** What was saved as `text`: nothing where that is none, or not of this app. */
function savedObject(text: string | null): unknown {
  try {
    return JSON.parse(text ?? '');
  } catch {
    // The app's own look, then.
    return undefined;
  }
}

/**
 * What the pages of this release write into each text as its version. Those before 2.0.6 write 1, so one
 * with that was saved last by such a page, which left out what it does not know.
 */
const version = 2;

/**
 * The settings a device saved, with the app's own look for whatever it did not or cannot say: `rows` is
 * what it saved of how the sidebar's rows look (`rowsText`), and `newer` both once more, by which what an
 * older page left out of either comes back (`newerText`).
 */
export function readAppearance(
  text: string | null,
  rows: string | null = null,
  newer: string | null = null,
): AppearanceSettings {
  const [appearance, own, kept] = [text, rows, newer].map(savedObject);
  if (!isObject(kept)) return settingsOf(appearance, own);
  const now = settingsOf(withItsThemes(appearance, kept.appearance), own);
  // Each by itself: a save that ended halfway leaves one from before.
  const last = (saved: unknown, copy: unknown) =>
    isObject(saved) && Number(saved.version) >= version ? saved : copy;
  return withNewer(now, settingsOf(last(appearance, kept.appearance), last(own, kept.rows)));
}
/**
 * What an older page `saved`, with the theme it begins with for each mode it says nothing of though one was
 * chosen here, as the `copy` has it: it leaves out its own first ones, the two theme.css holds, also where its
 * user went back to one of them from another, and with nothing else to say it saves no text at all. Where none
 * was chosen here either nobody can tell, and the app's own look is a new one.
 */
function withItsThemes(text: unknown, copy: unknown): unknown {
  const saved = isObject(text) ? text : {};
  if (Number(saved.version) >= version || !isObject(copy)) return text;
  const [themes, chosen] = [saved.themes, copy.themes].map((own) => (isObject(own) ? own : {}));
  const its = (['dark', 'light'] as const).filter((mode) => mode in chosen && !(mode in themes));
  return {
    ...saved,
    themes: { ...themes, ...Object.fromEntries(its.map((mode) => [mode, sheetTheme[mode]])) },
  };
}
function settingsOf(appearance: unknown, rows: unknown): AppearanceSettings {
  const saved = isObject(appearance) ? appearance : {};
  const own = isObject(rows) ? rows : undefined;
  return whole({
    ...savedSchema.parse(saved),
    rows: (own ? undefined : waysBefore(saved)) ?? readWays(own),
    ownRows: readOwnRows(own?.own),
  });
}
/** The settings with what follows from others of them. */
function whole(settings: AppearanceSettings): AppearanceSettings {
  const { rows, ownRows, themes } = settings;
  // A theme that is gone gives its place back.
  const theme = (mode: ThemeMode) =>
    themeFor(settings, mode).id === themes[mode] ? themes[mode] : defaultTheme[mode];
  return {
    ...settings,
    themes: { dark: theme('dark'), light: theme('light') },
    ownRows: withOwnRows(ownRows, rows),
  };
}
/** The settings of two tabs that both began with `base`, with what each changed. */
export const mergedAppearance = (
  base: AppearanceSettings,
  mine: AppearanceSettings,
  theirs: AppearanceSettings,
): AppearanceSettings => whole(mergedChanges(base, mine, theirs));

const isNamed = (value: unknown): value is { id: string }[] =>
  Array.isArray(value) && value.every((each) => isObject(each) && typeof each.id === 'string');
/**
 * What came of `base` in two places at once: what each changed of it, by its name or its id, and
 * `mine` where both did.
 */
export function mergedChanges<T>(base: T, mine: T, theirs: T): T {
  if (same(mine, base)) return theirs;
  if (same(theirs, base)) return mine;
  if (isNamed(base) && isNamed(mine) && isNamed(theirs)) {
    const [was, here, there] = [base, mine, theirs].map(
      (list) => new Map(list.map((each) => [each.id, each])),
    );
    return [...new Set([...there.keys(), ...here.keys()])].flatMap((id) => {
      const [before, one, other] = [was.get(id), here.get(id), there.get(id)];
      if (one && other) return [mergedChanges(before, one, other)!];
      const left = (one ?? other)!;
      // One that was removed in one place is gone, unless the other changed it meanwhile.
      return before && same(before, left) ? [] : [left];
    }) as T;
  }
  if (!isObject(base) || !isObject(mine) || !isObject(theirs)) return mine;
  const names = new Set([...Object.keys(theirs), ...Object.keys(mine)]);
  const each = [...names].map(
    (name) => [name, mergedChanges(base[name], mine[name], theirs[name])] as const,
  );
  return Object.fromEntries(each.filter(([, value]) => value !== undefined)) as T;
}

/**
 * What a page of a release before 2.0.6 makes of `settings` as it reads them, which is all it leaves of them
 * once it saves something of its own: it may be open in another tab still, or come from a computer that has
 * yet to be updated. What it says of themes is read by `withItsThemes`.
 */
function settingsThere(settings: AppearanceSettings): AppearanceSettings {
  const { own, rows, ownRows } = settings;
  const { ways, colors } = ownRows;
  return {
    ...settings,
    own: own.map(({ colors: { model: _, commands: _commands, ...colors }, ...theme }) => ({
      ...theme,
      colors,
    })),
    rows: waysThere(rows),
    ownRows: {
      ...(ways && { ways: waysThere(ways) }),
      ...(colors && { colors: waysThere({ ...rows, colors }).colors }),
    },
  };
}
/**
 * The settings as they are saved `now`, with what an older page left out of them since they were as in
 * `was`. Whatever was changed there is as it was made there.
 */
function withNewer(now: AppearanceSettings, was: AppearanceSettings): AppearanceSettings {
  const there = settingsThere(was);
  // A theme that was deleted there is gone.
  const ids = new Set(now.own.map(({ id }) => id));
  const own = was.own.filter(({ id }) => ids.has(id));
  const all = mergedChanges(there, now, { ...was, own });
  // How names at work look is one choice, of which an older page shows a part alone.
  const names = ({ rows: { work, colors } }: AppearanceSettings) => [work, colors.work];
  const rows = same(names(now), names(there)) ? all.rows : withNamesOf(all.rows, now.rows);
  // Such a page takes what it makes of the rows here for its user's own, and what shows it does not save twice: only
  // what is neither was made there.
  const { ways, colors } = now.ownRows;
  const { rows: shown, ownRows: kept } = there;
  const isMade = (own: object | undefined, ...known: unknown[]) =>
    !!own && !known.some((each) => same(each, own));
  const ownRows = {
    ...was.ownRows,
    ...(isMade(ways, shown, kept.ways) && { ways }),
    ...(isMade(colors, shown.colors, kept.colors) && { colors }),
  };
  return whole({ ...all, rows, ownRows });
}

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
const asText = (changed: object | undefined) =>
  changed && Object.keys(changed).length ? JSON.stringify({ version, ...changed }) : undefined;
function savedAppearance(settings: AppearanceSettings) {
  const { rows: _, ownRows: _own, ...changed } = changedAppearance(settings);
  return changed;
}
function savedRows(settings: AppearanceSettings) {
  // What shows of the user's own is there already.
  const { rows, ownRows } = settings;
  const own = Object.fromEntries(
    Object.entries(ownRows).filter(
      ([key, value]) => !same(value, key === 'ways' ? rows : rows.colors),
    ),
  );
  const kept = Object.keys(own).length ? { own } : {};
  return { ...changedAppearance(settings).rows, ...kept };
}
/** The settings as text to save, or nothing when the look is the app's own. */
export const appearanceText = (settings: AppearanceSettings) => asText(savedAppearance(settings));
/**
 * How the sidebar's rows look, saved by itself: a page of a release that knows nothing of it, still open
 * in another tab, leaves it out of what it saves of the settings.
 */
export const rowsText = (settings: AppearanceSettings) => asText(savedRows(settings));
/**
 * Both once more, for as long as a page of a release before 2.0.6 would leave out any of it (`withNewer`), and
 * once a theme was chosen, by which one that such a page leaves out is told (`withItsThemes`). To be saved after
 * them: until then the one from before goes with whatever such a page saved.
 */
export const newerText = (settings: AppearanceSettings) =>
  same(settings, settingsThere(settings)) && same(settings.themes, defaultTheme)
    ? undefined
    : asText({ appearance: savedAppearance(settings), rows: savedRows(settings) });
/** The settings with these rows, which its user can go back to where they made them themselves. */
export const withRows = (settings: AppearanceSettings, rows: RowWays): AppearanceSettings => ({
  ...settings,
  rows,
  ownRows: withOwnRows(settings.ownRows, rows),
});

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
