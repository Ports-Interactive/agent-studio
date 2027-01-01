// How the chats of the sidebar look while they work, wait, ended, were read, ask or failed: any
// number of ways at once, the color of each state, and the light beside what ended or asks. Picked
// by the user on 2026-12-28, after a day with grey names alone; every other way is a choice of
// Settings → Appearance, on this device. The native window has the same (native/src/look/ways.rs,
// native/look/ways.css): change both together. Both read their templates from row-templates.json.
// What draws them is in styles.css and the Row* components.
import { z } from 'zod';
import {
  black,
  contrast,
  isDark,
  mix as mixed,
  parseColor,
  readable,
  toHex,
  white,
  type Rgb,
} from './colors';
import shared from './row-templates.json';
import type { ThemeMode } from './themes';

/** How the name of a chat that works by itself looks, and what is beside it. */
export const worksWays = [
  'grey',
  'soft',
  'white',
  'tint',
  'full',
  'sweep',
  'line',
  'faded',
] as const;
/** What marks a chat that ended, asks or failed until its reader saw it. */
export const marksWays = ['ground', 'edge', 'name', 'tag', 'badge', 'bold'] as const;
/** What is left of that once they did. */
export const readsWays = ['same', 'check', 'time', 'name', 'edge', 'ground'] as const;
/** The light beside it. */
export const lightsWays = ['wash', 'strip', 'halo', 'rim', 'line', 'letters', 'breath'] as const;
export const rowSides = ['left', 'right'] as const;
export type WorksWay = (typeof worksWays)[number];
export type MarksWay = (typeof marksWays)[number];
export type ReadsWay = (typeof readsWays)[number];
export type LightsWay = (typeof lightsWays)[number];
export type RowSide = (typeof rowSides)[number];

export const worksNames: Record<WorksWay, string> = {
  grey: 'Grey',
  soft: 'Soft white',
  white: 'White',
  tint: 'In its color',
  full: 'In full color',
  sweep: 'Moving light',
  line: 'Line of steps',
  faded: 'Faded icons',
};
export const marksNames: Record<MarksWay, string> = {
  ground: 'Colored row',
  edge: 'Edge',
  name: 'Colored name',
  tag: 'Tag with its time',
  badge: 'On its icon',
  bold: 'Bold',
};
export const readsNames: Record<ReadsWay, string> = {
  same: 'The same, quieter',
  check: 'Hollow check',
  time: 'Since when',
  name: 'Tinted name',
  edge: 'Thin edge',
  ground: 'Faint row',
};
export const lightsNames: Record<LightsWay, string> = {
  wash: 'Soft row',
  strip: 'Strip at the edge',
  halo: 'Lamp',
  rim: 'Lit outline',
  line: 'Line below',
  letters: 'On the letters',
  breath: 'Fading in and out',
};

/** The colors a state can have, in the dark and in the light, where each is darker so as to be read. */
export const hues = {
  white: ['White', '#ececee', '#1d1d21'],
  grey: ['Grey', '#8b8b94', '#76767f'],
  red: ['Red', '#f4877d', '#cf3f34'],
  orange: ['Orange', '#fca864', '#c4600a'],
  amber: ['Amber', '#f2bd6b', '#a86a00'],
  yellow: ['Yellow', '#eed469', '#8b7000'],
  lime: ['Lime', '#c4e88c', '#578514'],
  green: ['Green', '#7cdd93', '#1f8a4b'],
  mint: ['Mint', '#acfdd1', '#059864'],
  aqua: ['Aqua', '#77e8dc', '#009fac'],
  teal: ['Teal', '#5fd3cf', '#0b8782'],
  blue: ['Blue', '#8ebdf5', '#2b6fd2'],
  violet: ['Violet', '#aa94fd', '#6b4fdc'],
  pink: ['Pink', '#f79cd0', '#bb3a87'],
} as const satisfies Record<string, readonly [name: string, dark: string, light: string]>;
export type Hue = keyof typeof hues;
export const hueNames = Object.keys(hues) as Hue[];
export const hueColor = (hue: Hue, mode: ThemeMode) => hues[hue][mode === 'dark' ? 1 : 2];

/**
 * The color of each state. What was read has that of what is finished until it gets its own, and so
 * have names at work, and the light that goes over them, that of what works.
 */
export type RowColors = {
  work: Hue;
  name?: Hue;
  sweep?: Hue;
  wait: Hue;
  done: Hue;
  read?: Hue;
  asks: Hue;
  bad: Hue;
};
export type RowState = keyof RowColors;
export const rowStates: { id: RowState; name: string }[] = [
  { id: 'work', name: 'Working' },
  { id: 'name', name: 'Name at work' },
  { id: 'sweep', name: worksNames.sweep },
  { id: 'wait', name: 'Waiting' },
  { id: 'done', name: 'Finished' },
  { id: 'read', name: 'Read' },
  { id: 'asks', name: 'Question' },
  { id: 'bad', name: 'Failed' },
];

/** The state whose color one has that has none of its own. */
const follows: Partial<Record<RowState, 'work' | 'done'>> = {
  name: 'work',
  sweep: 'work',
  read: 'done',
};
export const colorOf = (colors: RowColors, state: RowState): Hue =>
  colors[state] ?? colors[follows[state]!];
/** The same with `state` in that color, which is one of its own where it is not the one it follows. */
export function painted(colors: RowColors, state: RowState, hue: Hue): RowColors {
  const own = { ...colors, [state]: hue };
  if (follows[state] && hue === colors[follows[state]]) delete own[state as 'name'];
  return own;
}

const colorsOf = (work: Hue, wait: Hue, done: Hue, asks: Hue, bad: Hue): RowColors => ({
  work,
  wait,
  done,
  asks,
  bad,
});
/** Several colors at once, by a name. */
export const colorSets: { name: string; colors: RowColors }[] = [
  { name: 'Blue and green', colors: colorsOf('blue', 'grey', 'green', 'amber', 'red') },
  {
    name: 'Green and blue',
    colors: { ...colorsOf('green', 'grey', 'blue', 'amber', 'red'), name: 'mint', sweep: 'aqua' },
  },
  { name: 'Lime and blue', colors: colorsOf('lime', 'grey', 'blue', 'amber', 'red') },
  { name: 'White and lime', colors: colorsOf('white', 'grey', 'lime', 'amber', 'red') },
  { name: 'Teal and violet', colors: colorsOf('teal', 'grey', 'violet', 'yellow', 'red') },
  { name: 'Yellow and green', colors: colorsOf('yellow', 'grey', 'green', 'violet', 'red') },
  { name: 'Grey and orange', colors: colorsOf('grey', 'grey', 'orange', 'pink', 'red') },
  { name: 'Blue and white', colors: colorsOf('blue', 'grey', 'white', 'amber', 'red') },
  { name: 'Violet and pink', colors: colorsOf('violet', 'grey', 'pink', 'yellow', 'red') },
];
const setOf = (name: string) => colorSets.find((set) => set.name === name)!.colors;

export type RowWays = {
  work: WorksWay[];
  mark: MarksWay[];
  read: ReadsWay[];
  light: LightsWay[];
  /** From where the light comes. */
  sides: RowSide[];
  /** How strong it is, and how far it goes. */
  power: number;
  reach: number;
  colors: RowColors;
};
/** The least and the most of a light's strength and of how far it goes. */
export const litRange = { least: 10, most: 100 };
/**
 * Whether the light over names at work comes to each by its place in the list (name-places.ts): so it
 * goes down that at a slant.
 */
export const slants = ({ work }: RowWays) => work.includes('full') && work.includes('sweep');

/** Those the app begins with. */
export const firstWays = { ...shared.first, colors: setOf(shared.first.colors) } as RowWays;

/** Each way once, in the order they are listed. */
const each = <T extends string>(all: readonly T[], usual: T[]) =>
  z
    .array(z.unknown())
    .transform((own) => all.filter((way) => own.includes(way)))
    .catch(() => [...usual]);
const hue = (usual: Hue) => z.enum(hueNames).catch(usual);
const ownHue = z.enum(hueNames).optional().catch(undefined);
const range = (usual: number) =>
  z
    .number()
    .transform((value) => Math.min(litRange.most, Math.max(litRange.least, value)))
    .catch(usual);
const waysSchema = z.object({
  work: each(worksWays, firstWays.work),
  mark: each(marksWays, firstWays.mark),
  read: each(readsWays, firstWays.read),
  light: each(lightsWays, firstWays.light),
  // A light that comes from nowhere shows none.
  sides: each(rowSides, firstWays.sides).transform((own) =>
    own.length ? own : [...firstWays.sides],
  ),
  power: range(firstWays.power),
  reach: range(firstWays.reach),
  colors: z
    .object({
      work: hue(firstWays.colors.work),
      name: ownHue,
      sweep: ownHue,
      wait: hue(firstWays.colors.wait),
      done: hue(firstWays.colors.done),
      read: ownHue,
      asks: hue(firstWays.colors.asks),
      bad: hue(firstWays.colors.bad),
    })
    .transform(({ name, sweep, read, ...own }) => ({
      ...own,
      ...(name && { name }),
      ...(sweep && { sweep }),
      ...(read && { read }),
    }))
    .catch(firstWays.colors),
});

/** The ways a device saved, with those the app begins with for whatever it did not or cannot say. */
export const readWays = (saved: unknown): RowWays =>
  waysSchema.parse(saved && typeof saved === 'object' && !Array.isArray(saved) ? saved : {});

/** Whole rows to choose, as the native window offers them, but for what a phone's rows have no line for. */
export const rowTemplates = shared.templates.map(({ name, colors, ...own }) => ({
  name,
  ways: colors ? readWays({ ...shared.plain, ...own, colors: setOf(colors) }) : firstWays,
}));

/**
 * Whether two say the same, in whatever order each names its parts: what is read again has them in the
 * order of its schema, and what was changed since in the one it was put together in.
 */
export function same(one: unknown, other: unknown): boolean {
  if (!one || !other || typeof one !== 'object' || typeof other !== 'object') return one === other;
  if (Array.isArray(one) !== Array.isArray(other)) return false;
  const [these, those] = [one, other] as Record<string, unknown>[];
  const names = new Set([...Object.keys(these), ...Object.keys(those)]);
  return [...names].every((name) => same(these[name], those[name]));
}
/** The name of the template these are, or of the set these colors are: none for the reader's own. */
export const templateName = (ways: RowWays) =>
  rowTemplates.find((each) => same(each.ways, ways))?.name;
export const colorsName = (colors: RowColors) =>
  colorSets.find((each) => same(each.colors, colors))?.name;

/** What the reader made last by themselves, to be chosen again beside what has a name. */
export type OwnRows = { ways?: RowWays; colors?: RowColors };
export const readOwnRows = (saved: unknown): OwnRows => {
  const { ways, colors } = (saved && typeof saved === 'object' ? saved : {}) as OwnRows;
  return {
    ...(ways && { ways: readWays(ways) }),
    ...(colors && { colors: readWays({ colors }).colors }),
  };
};
/** The same with `ways` among them, as far as those have no name. */
export const withOwnRows = (own: OwnRows, ways: RowWays): OwnRows => ({
  ...own,
  ...(!templateName(ways) && { ways }),
  ...(!colorsName(ways.colors) && { colors: ways.colors }),
});

/** The colors that releases before 2.0.6 do not know. */
const newerHues: Hue[] = ['mint', 'aqua'];
/**
 * What a page of such a release makes of `ways` as it reads them: it knows no names in full color, and
 * no color of those or of the light over them either.
 */
export const waysThere = ({ colors, ...ways }: RowWays): RowWays =>
  readWays({
    ...ways,
    work: ways.work.filter((way) => way !== 'full'),
    colors: Object.fromEntries(
      Object.entries(colors).filter(
        ([state, own]) => !newerHues.includes(own) && !['name', 'sweep'].includes(state),
      ),
    ),
  });
/** `ways` with the names at work as `other` has them: how they look, their color and that of the light. */
export function withNamesOf(ways: RowWays, other: RowWays): RowWays {
  const { work, name, sweep } = other.colors;
  return readWays({ ...ways, work: other.work, colors: { ...ways.colors, work, name, sweep } });
}

/**
 * What a release before kept of three choices in the place of all of these: how grey names at work
 * were, their faded icons and the colored rows of what ended or asked. Whoever changed one of them
 * keeps their rows, in the ways those stand for; whoever changed none has what the app begins with.
 */
export function waysBefore(saved: Record<string, unknown>): RowWays | undefined {
  const { atWork, fadedIcons, colouredRows } = saved;
  if (atWork === undefined && fadedIcons === undefined && colouredRows === undefined)
    return undefined;
  const grey: WorksWay = atWork === 'off' || atWork === 'little' ? 'soft' : 'grey';
  return {
    ...firstWays,
    work: fadedIcons === false ? [grey] : [grey, 'faded'],
    mark: colouredRows === false ? [] : ['ground'],
    read: [],
    light: [],
    colors: setOf('Lime and blue'),
  };
}

const mix = (one: string, share: number, other: string) =>
  `color-mix(in srgb, ${one} ${Math.round(share * 100) / 100}%, ${other})`;

/**
 * What a color comes to on `ground`, where it would not read there, or none of the ground's letters on it: as it
 * is, or lighter or darker. What lies on that ground is a little nearer to its `ink`.
 */
function readsOn(ground: Rgb, ink: Rgb): (own: Rgb) => string {
  // In the list the open chat's, as styles.css has it, and on a page its cards. Where not even white or black would
  // read on both, the ground alone counts.
  const both = [ground, mixed(ground, ink, 0.08)];
  const best = (on: Rgb[]) =>
    Math.max(...[white, black].map((end) => Math.min(...on.map((each) => contrast(end, each)))));
  const grounds = best(both) >= 4.5 ? both : [ground];
  // As much as small text needs. On a ground in the middle nothing but near white or near black reads so well, and all
  // states would look the same: there it is less, by which each keeps its hue.
  const ratio = Math.min(4.5, 0.75 * best(grounds));
  // Rounded first as it is written, so what is checked is what shows.
  return (own) => toHex(readable(parseColor(toHex(own))!, grounds, ratio));
}

/**
 * The values their styles go by, on the root element: each state's color, and those of names, as they read in
 * the list of a theme that `shows` these. What runs and what is over has its color on a page too, where it is
 * `--c-work` and `--c-done`: a theme can have a dark list beside a light page.
 */
export function rowTokens(
  ways: RowWays,
  mode: ThemeMode,
  shows: { sidebar: string; background: string; text: string; muted: string },
): Record<string, string> {
  const [ground, page, ink, faint] = [shows.sidebar, shows.background, shows.text, shows.muted].map(
    (own) => parseColor(own)!,
  );
  const [reads, readsOnPage] = [readsOn(ground, ink), readsOn(page, ink)];
  const color = (own: Hue, reader = reads) => reader(parseColor(hueColor(own, mode))!);
  const works = color(ways.colors.work);
  const names = color(colorOf(ways.colors, 'name'));
  const read = color(colorOf(ways.colors, 'read'));
  const [text, soft, muted, quiet] = [
    'var(--text)',
    'var(--text-secondary)',
    'var(--text-muted)',
    'var(--text-quiet)',
  ];
  // For a name at work, one that waits, one under another chat, and the time.
  const inks: Partial<Record<WorksWay, [string, string, string, string]>> = {
    grey: [quiet, quiet, quiet, quiet],
    soft: [soft, soft, muted, muted],
    white: [text, text, soft, muted],
    tint: [mix(names, 55, soft), soft, mix(names, 40, muted), mix(names, 40, muted)],
    // One that waits, and the time, are quieter beside it.
    full: [names, mix(soft, 50, quiet), names, quiet],
  };
  const chosen = ways.work.filter((way) => way in inks);
  const own: WorksWay[] = chosen.length ? chosen : ['soft'];
  // Several inks are one, each by the same share.
  const blended = (at: number) =>
    own.map((way) => inks[way]![at]).reduce((had, ink, count) => mix(ink, 100 / (count + 1), had));
  const waits = color(ways.colors.wait);
  // Brighter is what stands out more from the list's ground.
  const [pale, bright] = isDark(ground) ? ['#ececee', '#ffffff'] : ['#101014', '#000000'];
  // The light over names has its own color. Where they show that very one it is brighter, or nothing of it would be
  // seen, and so it is where it goes in the color of what works over names that show none.
  const light = color(colorOf(ways.colors, 'sweep'));
  const under = own.includes('tint') || own.includes('full') ? names : works;
  const [band, core] =
    light === under
      ? [own.includes('tint') ? mix(light, 50, pale) : light, mix(light, 45, bright)]
      : [light, light];
  return {
    '--row-work': works,
    '--row-wait': waits,
    '--row-rest': mix(waits, 70, 'var(--bg-sidebar)'),
    '--row-done': color(ways.colors.done),
    '--row-read': read,
    // What was read, in a quieter voice.
    '--row-dim': reads(mixed(faint, parseColor(read)!, 0.66)),
    '--row-asks': color(ways.colors.asks),
    '--row-bad': color(ways.colors.bad),
    '--row-works': blended(0),
    '--row-waits': blended(1),
    '--row-below': blended(2),
    '--row-when': blended(3),
    // And the time on the open chat's ground, where the quietest would not read.
    '--row-when-on': reads(faint),
    // The name of the open chat is brighter, and white where those at work are not grey.
    '--row-open': own.every((way) => way === 'grey') ? soft : text,
    // The light that goes over names, at its middle and beside that.
    '--row-core': core,
    '--row-band': band,
    '--c-work': color(ways.colors.work, readsOnPage),
    '--c-done': color(ways.colors.done, readsOnPage),
  };
}

/** How a light fades: fast at first, then slowly to nothing. */
function fades(share: number, reach: number, curve: number): string {
  const stops = 12;
  return Array.from({ length: stops + 1 }, (_, at) => {
    const along = at / stops;
    const shows = share * (1 - along) ** curve;
    return `color-mix(in srgb, var(--is) ${shows.toFixed(1)}%, transparent) ${(reach * along).toFixed(1)}%`;
  }).join(', ');
}

/** The lights of a row that is marked. */
export type RowLit = {
  /** Each by its class, with what it says of itself. */
  each: { kind: string; style: string }[];
  /** The ground of the letters of the name, where they are lit. */
  letters?: string;
};

function lit({ light, sides, power, reach, mark }: RowWays): RowLit {
  const [p, r] = [power / 100, reach / 100];
  const has = (way: LightsWay) => light.includes(way);
  // What comes and goes is a light: the lamp where there is none beside it but the letters, which stay to
  // be read.
  const lamp =
    has('halo') || (has('breath') && light.every((way) => way === 'breath' || way === 'letters'));
  const along = (share: number, far: number, curve: number) =>
    sides
      .map(
        (side) =>
          `linear-gradient(${side === 'left' ? 90 : 270}deg, ${fades(Math.min(share, 100), far, curve)})`,
      )
      .join(', ');
  const each: RowLit['each'] = [];
  if (has('rim')) {
    each.push({ kind: 'rim', style: `background:${along(130 * p, 25 + 110 * r, 1.6)}` });
    each.push({
      kind: 'rim-in',
      style: `background:${along(24 * p, 20 + 85 * r, 1.8)}, var(--under)`,
    });
  }
  if (has('wash'))
    each.push({ kind: 'wash', style: `background:${along(52 * p, 25 + 100 * r, 2.1)}` });
  if (has('line')) {
    const wide = 20 + 75 * r;
    const up = sides.map(
      (side) =>
        `radial-gradient(${wide}% 100% at ${side === 'left' ? 0 : 100}% 100%, ${fades(Math.min(55 * p, 100), 100, 2)})`,
    );
    each.push({ kind: 'line-up', style: `background:${up.join(', ')}` });
    each.push({ kind: 'line', style: `background:${along(165 * p, 25 + 110 * r, 1.5)}` });
  }
  for (const side of sides) {
    if (has('strip')) {
      const long = 50 + 380 * r;
      const at = side === 'left' ? 0 : 100;
      each.push({
        kind: `strip ${side}`,
        style: `width:${long}px;background:radial-gradient(${long}px 34px at ${at}% 50%, ${fades(Math.min(72 * p, 100), 100, 2.1)})`,
      });
    }
    if (lamp) {
      // It shines around the print at the left, and at the right around the tag there, which is
      // wider than the mark that stands there without one.
      const tagged = side === 'right' && mark.includes('tag');
      const [wide, high] = [60 + 150 * r + (tagged ? 50 : 0), 50 + 70 * r];
      const middle = side === 'left' ? 16 : tagged ? 36 : 15;
      each.push({
        kind: `halo ${side}`,
        style: `width:${wide}px;height:${high}px;--halo-in:${middle - wide / 2}px;background:radial-gradient(closest-side, ${fades(Math.min(100 * p, 100), 100, 2.5)})`,
      });
    }
  }
  if (!has('letters')) return { each };
  const both = sides.length === 2;
  const strong = mix('var(--is)', Math.min(40 + 100 * p, 100), 'var(--text)');
  const half = mix('var(--is)', 20 + 65 * p, 'var(--text)');
  // From both sides each goes no further than the middle.
  const [halves, ends] = both
    ? [(6 + 42 * r) / 2, Math.min((20 + 95 * r) / 2, 50)]
    : [6 + 42 * r, 20 + 95 * r];
  const stops = [strong, `${half} ${halves}%`, `var(--text) ${ends}%`];
  if (both) stops.push(`var(--text) ${100 - ends}%`, `${half} ${100 - halves}%`, strong);
  const turn = sides.includes('left') ? 90 : 270;
  return { each, letters: `linear-gradient(${turn}deg, ${stops.join(', ')})` };
}

let known: { ways: RowWays; lit: RowLit } | undefined;
/** The lights of a marked row, worked out once for all of them. */
export function rowLit(ways: RowWays): RowLit {
  if (known?.ways !== ways) known = { ways, lit: lit(ways) };
  return known.lit;
}
