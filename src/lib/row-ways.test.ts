import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { contrast, mix, parseColor } from './colors';
import {
  colorSets,
  colorsName,
  firstWays,
  hueNames,
  hues,
  lightsNames,
  lightsWays,
  marksNames,
  marksWays,
  readsNames,
  readsWays,
  readOwnRows,
  readWays,
  rowLit,
  rowSides,
  rowTemplates,
  rowTokens,
  templateName,
  waysBefore,
  withOwnRows,
  worksNames,
  worksWays,
  type RowWays,
} from './row-ways';

import shared from './row-templates.json';
import { lookOf, presets, presetTheme } from './themes';

const native = readFileSync('native/src/look/ways.rs', 'utf8');

describe('the ways of the rows', () => {
  it('are the same in the native window', () => {
    const named = (word: string, name: string) => {
      const variant = [...native.matchAll(/(\w+) = "(\w+)"/g)].filter((own) => own[2] === word);
      expect(
        variant.some((own) => native.includes(`Self::${own[1]} => "${name}"`)),
        `${word} is called ${name}`,
      ).toBe(true);
    };
    const all: [readonly string[], Record<string, string>][] = [
      [worksWays, worksNames],
      [marksWays, marksNames],
      [readsWays, readsNames],
      [lightsWays, lightsNames],
    ];
    for (const [ways, names] of all) for (const way of ways) named(way, names[way]);
    // A phone's rows have no second line that could say what each asks.
    const marks = /enum? ?Mark \{([^}]+)\}|\n    Mark \{([^}]+)\}/.exec(native)!;
    const words = [...(marks[1] ?? marks[2]).matchAll(/"(\w+)"/g)].map((own) => own[1]);
    expect(words.filter((word) => word !== 'says')).toEqual([...marksWays]);
    for (const hue of hueNames) {
      const [name, dark, light] = hues[hue];
      expect(native).toContain(`Self::${name} => "${dark}"`);
      expect(native).toContain(`Self::${name} => "${light}"`);
    }
    const sets = [...native.matchAll(/set\("([^"]+)", \[([^\]]+)\]\)/g)].map((own) => [
      own[1],
      own[2].toLowerCase().split(', '),
    ]);
    expect(sets).toEqual(
      colorSets.map(({ name, colors }) => [
        name,
        [colors.work, colors.wait, colors.done, colors.asks, colors.bad],
      ]),
    );
  });

  it('are read one by one, each once and in its place', () => {
    expect(readWays(undefined)).toEqual(firstWays);
    expect(readWays('none')).toEqual(firstWays);
    expect(
      readWays({
        work: ['sweep', 'grey', 'sweep', 'hologram'],
        mark: 'tag',
        read: [],
        sides: [],
        power: 400,
        reach: 2,
        colors: { work: 'mauve', done: 'pink', read: 'mauve' },
      }),
    ).toEqual({
      ...firstWays,
      work: ['grey', 'sweep'],
      read: [],
      power: 100,
      reach: 10,
      // What was read has the color of what is finished until it gets one of its own.
      colors: { ...firstWays.colors, done: 'pink' },
    });
    // Which it keeps, whatever that of what is finished comes to.
    expect(readWays({ colors: { done: 'teal', read: 'teal' } }).colors.read).toBe('teal');
  });

  it('take over the rows of whoever changed those of before', () => {
    expect(waysBefore({ corners: 2 })).toBeUndefined();
    expect(waysBefore({ atWork: 'medium' })).toMatchObject({
      work: ['grey', 'faded'],
      mark: ['ground'],
      read: [],
      light: [],
    });
    expect(waysBefore({ atWork: 'off', fadedIcons: false, colouredRows: false })).toMatchObject({
      work: ['soft'],
      mark: [],
    });
  });

  it('come as whole rows of which one is on at most', () => {
    const texts = rowTemplates.map(({ ways }) => JSON.stringify(readWays(ways)));
    expect(new Set(texts).size).toBe(texts.length);
    expect(texts).toEqual(rowTemplates.map(({ ways }) => JSON.stringify(ways)));
    for (const { name, ways } of rowTemplates) expect(templateName(ways)).toBe(name);
    for (const { name, colors } of colorSets) expect(colorsName(colors)).toBe(name);
  });

  // The native window reads the same file (native/src/customize/templates.rs), so neither can offer
  // others than the other. Whatever a word is that the page does not know would be left out in silence.
  it('are read whole from the file both windows have them in', () => {
    const known = (word: string, ways: readonly string[]) => ways.includes(word) || word === 'says';
    for (const own of [shared.first, shared.plain, ...shared.templates]) {
      const { work = [], mark = [], read = [], light = [] } = own as Partial<RowWays>;
      expect(work.every((word) => known(word, worksWays))).toBe(true);
      expect(mark.every((word) => known(word, marksWays))).toBe(true);
      expect(read.every((word) => known(word, readsWays))).toBe(true);
      expect(light.every((word) => known(word, lightsWays))).toBe(true);
    }
    expect(readWays(firstWays)).toEqual(firstWays);
    const beacon = rowTemplates.find(({ name }) => name === 'Beacon')!.ways;
    expect(beacon).toMatchObject({ light: ['wash', 'breath'], power: 75, reach: 45 });
    expect(beacon.colors.done).toBe('orange');
  });

  it("are the reader's own where nothing has their name, and those are kept beside the others", () => {
    const colors = { ...firstWays.colors, read: 'pink' as const };
    const own = { ...firstWays, colors };
    expect([templateName(own), colorsName(colors)]).toEqual([undefined, undefined]);
    const quiet = rowTemplates[1].ways;
    const kept = withOwnRows(withOwnRows({}, own), quiet);
    expect(kept).toEqual({ ways: own, colors });
    // Another combination of theirs takes its place, and their colors stay until they make others.
    const lamps = { ...quiet, power: 90 };
    expect(withOwnRows(kept, lamps)).toEqual({ ways: lamps, colors });
    expect(readOwnRows(JSON.parse(JSON.stringify(kept)))).toEqual(kept);
    expect(readOwnRows(undefined)).toEqual({});
    expect(readOwnRows('own')).toEqual({});
  });
});

describe('what the styles go by', () => {
  const shown = (id: string) => lookOf(presetTheme(id)!).shown;
  const value = (ways: Partial<RowWays>, name: string) =>
    rowTokens({ ...firstWays, ...ways }, 'dark', shown('graphite'))[name];

  it('is one ink of all that were chosen, each by the same share', () => {
    expect(value({}, '--row-work')).toBe('#8ebdf5');
    expect(value({}, '--row-read')).toBe(value({}, '--row-done'));
    expect(value({}, '--row-works')).toBe(
      'color-mix(in srgb, color-mix(in srgb, #8ebdf5 55%, var(--text-secondary)) 50%, var(--text-quiet))',
    );
    expect(value({}, '--row-open')).toBe('var(--text)');
    // The moving light alone goes over names in a soft white.
    expect(value({ work: ['sweep'] }, '--row-works')).toBe('var(--text-secondary)');
    expect(value({ work: [] }, '--row-works')).toBe('var(--text-secondary)');
    expect(value({ work: ['grey'] }, '--row-open')).toBe('var(--text-secondary)');
  });

  // A tag is a color with letters of the list's ground on it, and a mark one on that ground, which is another one
  // where the chat is open. What was read has a quieter color of its own, that reads as well.
  it('is a color that reads on whatever ground a row has', () => {
    for (const theme of presets) {
      const shows = lookOf(theme).shown;
      const [sidebar, text] = [shows.sidebar, shows.text].map((one) => parseColor(one)!);
      for (const done of hueNames) {
        const ways = { ...firstWays, colors: { ...firstWays.colors, done } };
        const tokens = rowTokens(ways, theme.mode, shows);
        for (const ground of [sidebar, mix(sidebar, text, 0.08)])
          for (const name of ['--row-done', '--row-dim']) {
            const reads = contrast(parseColor(tokens[name])!, ground);
            expect(reads, `${name} ${done} in ${theme.id}`).toBeGreaterThan(4.49);
          }
      }
    }
  });

  // On a gray in the middle only near white or near black reads so well. There each state still has a color of its own.
  it('tells the states apart on whatever ground the list has', () => {
    const states = ['--row-work', '--row-wait', '--row-done', '--row-asks', '--row-bad'];
    const grays = ['#4a4a4a', '#6a6a6a', '#707070', '#757575', '#808080'];
    for (const sidebar of [...grays, '#5fd3cf', '#1f8a4b', '#c4600a'])
      for (const text of ['#ffffff', '#000000'])
        for (const mode of ['dark', 'light'] as const) {
          const tokens = rowTokens(firstWays, mode, { sidebar, text, muted: text });
          const colors = states.map((name) => parseColor(tokens[name])!);
          for (const [at, one] of colors.entries()) {
            const says = `${states[at]} on ${sidebar} with ${text}, ${mode}`;
            expect(contrast(one, parseColor(sidebar)!), says).toBeGreaterThan(3.3);
            for (const other of colors.slice(at + 1)) {
              const apart = [one.r - other.r, one.g - other.g, one.b - other.b];
              expect(Math.max(...apart.map(Math.abs)), says).toBeGreaterThan(12);
            }
          }
        }
  });

  it('is a light as strong as chosen, that goes as far', () => {
    const [strip, ...others] = rowLit(firstWays).each;
    expect(others).toEqual([]);
    expect(strip.kind).toBe('strip right');
    expect(strip.style).toMatch(/^width:183px;background:radial-gradient\(183px 34px at 100% 50%/);
    expect(strip.style).toContain('color-mix(in srgb, var(--is) 43.2%, transparent) 0.0%');
    expect(rowLit(firstWays)).toBe(rowLit(firstWays));
    const all = rowLit({ ...firstWays, light: [...lightsWays], sides: [...rowSides] });
    expect(all.each.map(({ kind }) => kind)).toEqual([
      'rim',
      'rim-in',
      'wash',
      'line-up',
      'line',
      'strip left',
      'halo left',
      'strip right',
      'halo right',
    ]);
    expect(all.letters).toBeTruthy();
  });

  it('comes and goes as a lamp where there is no other light, and takes no word along', () => {
    const lit = (...light: RowWays['light']) => rowLit({ ...firstWays, light }).each;
    expect(lit('halo')).toHaveLength(1);
    expect(lit('breath')).toEqual(lit('halo'));
    expect(lit('letters', 'breath')).toEqual(lit('halo'));
    expect(lit('strip', 'breath')).toEqual(lit('strip'));
    expect(lit('letters')).toEqual([]);
  });

  it('is on the letters as strong as chosen, and from both sides goes to the middle', () => {
    for (const sides of [rowSides.slice(0, 1), [...rowSides]]) {
      const letters = (power: number, reach = 35) =>
        rowLit({ ...firstWays, light: ['letters'], sides, power, reach }).letters!;
      const each = Array.from({ length: 91 }, (_, at) => letters(10 + at));
      expect(new Set(each).size, sides.join()).toBe(91);
      for (let reach = 10; reach <= 100; reach += 5) {
        // Without how much of the color each stop has.
        const stops = letters(60, reach).replaceAll(/var\(--is\) [\d.]+%/g, '');
        const places = [...stops.matchAll(/([\d.]+)%/g)].map(([, place]) => Number(place));
        expect(places).toHaveLength(sides.length === 2 ? 4 : 2);
        expect(places, `${sides} ${reach}`).toEqual(places.toSorted((a, b) => a - b));
      }
    }
  });
});
