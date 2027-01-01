import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { contrast, difference, fromHsv, mix, parseColor, toHex, type Rgb } from './colors';
import {
  baseColors,
  defaultTheme,
  lookOf,
  otherColors,
  ownThemeSchema,
  presets,
  presetTheme,
  readThemeText,
  themeLook,
  themeText,
  withColor,
  type Theme,
  type ThemeMode,
} from './themes';

const declarations = (text: string) =>
  Object.fromEntries(
    [...text.matchAll(/^\s*(--[a-z0-9-]+):\s*([^;]+);/gm)].map((match) => [
      match[1],
      match[2].trim(),
    ]),
  );
const [darkSheet, lightSheet] = readFileSync('src/lib/theme.css', 'utf8').split(
  ":root[data-theme='light']",
);
const sheet: Record<ThemeMode, Record<string, string>> = {
  dark: declarations(darkSheet),
  light: { ...declarations(darkSheet), ...declarations(lightSheet) },
};

const rgb = (color: string) => parseColor(color)!;
/** A token's color as it shows on a ground, its opacity included. */
function shownOn(value: string, ground: Rgb): Rgb {
  const parts = /^rgb\((\d+) (\d+) (\d+) \/ ([\d.]+)\)$/.exec(value);
  if (!parts) return rgb(value);
  const [r, g, b, alpha] = parts.slice(1).map(Number);
  return mix(ground, { r, g, b }, alpha);
}

const theme = (colors: Partial<Theme['colors']>, rest: Partial<Theme> = {}): Theme => ({
  id: 'mine',
  name: 'Mine',
  mode: 'dark',
  colors: { accent: '#c4e88c', background: '#111113', text: '#ececee', ...colors },
  ...rest,
});

describe('built-in themes', () => {
  it('have their own ids and names, one default for each appearance', () => {
    expect(new Set(presets.map(({ id }) => id)).size).toBe(presets.length);
    expect(new Set(presets.map(({ name }) => name)).size).toBe(presets.length);
    for (const mode of ['dark', 'light'] as const)
      expect(presets.find((each) => each.mode === mode)?.id).toBe(defaultTheme[mode]);
  });

  it('are dark or light as they say', () => {
    for (const each of presets) expect(themeLook(each).base, each.name).toBe(each.mode);
  });

  it('read like one of the user’s own', () => {
    for (const each of presets) expect(ownThemeSchema.parse(each), each.name).toEqual(each);
  });

  it('leave the two looks theme.css holds whole to it', () => {
    for (const mode of ['dark', 'light'] as const)
      expect(lookOf(presetTheme(defaultTheme[mode])!).tokens).toEqual({});
    expect(Object.keys(lookOf(presetTheme('nord')!).tokens).length).toBeGreaterThan(40);
  });

  it('keep text, controls, status and code readable', () => {
    for (const each of presets) {
      const { tokens, shown } = themeLook(each);
      const ratio = (color: string, ground: string) => contrast(rgb(color), rgb(ground));
      for (const ground of [shown.background, shown.sidebar, tokens['--surface-1']]) {
        expect(ratio(shown.text, ground), `${each.name} text`).toBeGreaterThanOrEqual(5);
        expect(ratio(shown.secondary, ground), `${each.name} secondary`).toBeGreaterThanOrEqual(
          4.5,
        );
        expect(ratio(shown.muted, ground), `${each.name} muted`).toBeGreaterThanOrEqual(4.5);
        expect(ratio(tokens['--accent-text'], ground), each.name).toBeGreaterThanOrEqual(4.5);
      }
      const quiet = ratio(tokens['--text-quiet'], shown.sidebar);
      expect(quiet, `${each.name} chat at work`).toBeGreaterThanOrEqual(4.45);
      expect(quiet, each.name).toBeLessThanOrEqual(ratio(shown.muted, shown.sidebar) + 0.05);
      expect(ratio(tokens['--accent-fg'], shown.accent), each.name).toBeGreaterThanOrEqual(4.5);
      // How far a limit is off its pace is told in words of its color, on every ground. That is 4.5:1
      // before the ground is rounded to the color it is written as.
      const look = { ...sheet[each.mode], ...tokens };
      const grounds = ['--bg', '--bg-sidebar', '--surface-1', '--surface-2'].map((name) =>
        rgb(look[name]),
      );
      // The row one points at, in a menu.
      grounds.push(shownOn(look['--active'], rgb(look['--surface-overlay'])));
      for (const key of ['good', 'steady', 'watch', 'danger'])
        for (const ground of grounds)
          expect(
            contrast(rgb(look[`--pace-${key}`]), ground),
            `${each.name} ${key} pace on ${toHex(ground)}`,
          ).toBeGreaterThanOrEqual(4.48);
      for (const key of ['success', 'warning', 'danger', 'info'] as const)
        expect(ratio(shown[key], shown.background), `${each.name} ${key}`).toBeGreaterThanOrEqual(
          4.1,
        );
      for (const key of ['keyword', 'string', 'number', 'title', 'type'] as const)
        expect(ratio(shown[key], shown.code), `${each.name} ${key}`).toBeGreaterThanOrEqual(4);
      expect(ratio(shown.comment, shown.code), `${each.name} comment`).toBeGreaterThanOrEqual(3);
    }
  });

  // One an author named stays as they named it. Every other is worked out for all it stands on.
  it('reach 4.5 to 1 on washes, cards and changed lines by the colors that none of them names', () => {
    for (const each of presets) {
      const tokens = { ...sheet[each.mode], ...lookOf(each).tokens };
      const named = (key: string) => key in each.colors;
      const reads = (color: string, grounds: string[], wash?: string) => {
        for (const own of grounds) {
          const ground = wash ? shownOn(tokens[wash], rgb(tokens[own])) : rgb(tokens[own]);
          const ratio = contrast(shownOn(tokens[color], ground), ground);
          const where = `${each.name}: ${color} on ${own}${wash ? ` under ${wash}` : ''}`;
          expect(Math.round(ratio * 100) / 100, where).toBeGreaterThanOrEqual(4.5);
        }
      };
      const pages = ['--bg', '--bg-sidebar', '--surface-1'];
      reads('--accent-text', [...pages, '--surface-2']);
      reads('--accent-text', [...pages, '--surface-2'], '--accent-soft');
      for (const key of ['success', 'warning', 'danger', 'info'].filter((key) => !named(key))) {
        reads(`--${key}`, [...pages, '--surface-2']);
        reads(`--${key}`, pages, `--${key}-soft`);
      }
      for (const [key, wash] of [
        ['success', '--diff-add-bg'],
        ['danger', '--diff-remove-bg'],
      ].filter(([key]) => !named(key)))
        for (const own of [undefined, wash]) reads(`--code-${key}`, ['--code-bg'], own);
      const washes = ['--diff-add-bg', '--diff-remove-bg', '--diff-hunk-bg'];
      const codes = ['comment', 'keyword', 'string', 'number', 'title', 'type'];
      for (const key of codes.filter((key) => !named(key)))
        for (const wash of [undefined, ...washes]) reads(`--syntax-${key}`, ['--code-bg'], wash);
      reads('--diff-add-text', ['--code-bg'], '--diff-add-bg');
      reads('--diff-remove-text', ['--code-bg'], '--diff-remove-bg');
      for (const solid of ['--danger-solid', '--danger-solid-hover']) reads('--on-solid', [solid]);
    }
  });

  it('have the accent as text reach 4.5 to 1 where it is pointed at', () => {
    for (const each of presets) {
      const tokens = { ...sheet[each.mode], ...lookOf(each).tokens };
      const text = rgb(tokens['--accent-text-hover']);
      for (const page of ['--bg', '--bg-sidebar', '--surface-1']) {
        const ground = shownOn(tokens['--accent-soft-hover'], rgb(tokens[page]));
        const ratio = Math.round(contrast(text, ground) * 100) / 100;
        expect(ratio, `${each.name} on ${page}`).toBeGreaterThanOrEqual(4.5);
      }
    }

  });

  it('show the colors they name as they name them', () => {
    for (const each of presets) {
      const { shown } = themeLook(each);
      for (const [key, color] of Object.entries(each.colors))
        expect(shown[key as keyof typeof shown], `${each.name} ${key}`).toBe(color);
    }
  });
});

// Code stands on a ground of its own, which may be light where the window is dark.
describe('the ground of code', () => {
  const colors = { accent: '#3daa46', background: '#444444', text: '#ffffff' };
  const ofCode = /^--(code|syntax|diff)-/;
  const outside = (tokens: Record<string, string>) =>
    Object.entries(tokens).filter(([name]) => !ofCode.test(name));

  it('changes nothing outside of it', () => {
    for (const code of ['#ffffff', '#000000', '#7ed6a2']) {
      const own = themeLook({ colors: { ...colors, code }, contrast: 0 });
      expect(outside(own.tokens), code).toEqual(
        outside(themeLook({ colors, contrast: 0 }).tokens),
      );
    }
  });

  it('has what went well and what failed in colors that read there, and elsewhere in others', () => {
    for (const code of ['#ffffff', '#000000', '#444444', undefined]) {
      const own = themeLook({ colors: { ...colors, code }, contrast: 0 });
      const tokens = { ...sheet.dark, ...own.tokens };
      const ground = rgb(tokens['--code-bg']);
      for (const name of ['--code-success', '--code-danger', '--code-text', '--syntax-deletion'])
        expect(contrast(rgb(tokens[name]), ground), `${name} on ${code}`).toBeGreaterThan(4.45);
      for (const [name, wash] of [
        ['--diff-add-text', '--diff-add-bg'],
        ['--diff-remove-text', '--diff-remove-bg'],
        ['--diff-hunk-text', '--diff-hunk-bg'],
      ]) {
        const line = shownOn(tokens[wash], ground);
        expect(contrast(rgb(tokens[name]), line), `${name} on ${code}`).toBeGreaterThan(4.45);
      }
      for (const name of ['--success', '--warning', '--danger', '--info'])
        for (const page of ['--bg', '--bg-sidebar'])
          expect(contrast(rgb(tokens[name]), rgb(tokens[page])), name).toBeGreaterThan(4.45);
    }
  });
});

describe('a theme’s tokens', () => {
  it('copy theme.css’s status, syntax, time and series colors', () => {
    for (const mode of ['dark', 'light'] as const)
      for (const [name, color] of Object.entries(baseColors[mode]))
        expect(sheet[mode][name], `${mode} ${name}`).toBe(color);
  });

  it('come out close to theme.css for its own colors', () => {
    for (const [mode, apart] of [
      ['dark', 0.02],
      ['light', 0.045],
    ] as const) {
      const { tokens } = themeLook(presetTheme(defaultTheme[mode])!);
      const ground = rgb(sheet[mode]['--bg']);
      for (const [name, value] of Object.entries(tokens)) {
        expect(sheet[mode][name], `${name} is a token of theme.css`).toBeTruthy();
        expect(
          difference(shownOn(value, ground), shownOn(sheet[mode][name], ground)),
          `${mode} ${name}: ${value}, in theme.css ${sheet[mode][name]}`,
        ).toBeLessThan(apart);
      }
    }
  });

  it('are colors alone, whatever was chosen', () => {
    for (const each of presets)
      for (const [name, value] of Object.entries(themeLook(each).tokens)) {
        expect(name).toMatch(/^--[a-z0-9-]+$/);
        expect(value).toMatch(/^(#[0-9a-f]{6}|rgb\(\d+ \d+ \d+ \/ [\d.]+\))$/);
      }
  });

  it('take the colors a theme names', () => {
    const { tokens } = themeLook(
      theme({ sidebar: '#0a0a20', border: '#445566', danger: '#ff5555', bubble: '#7c4dff' }),
    );
    expect(tokens['--bg-sidebar']).toBe('#0a0a20');
    expect(tokens['--border']).toBe('#445566');
    expect(tokens['--danger']).toBe('#ff5555');
    expect(tokens['--pace-danger']).toBe('#ff5555');
    expect(tokens['--bubble-bg']).toBe('#7c4dff');
    expect(contrast(rgb(tokens['--bubble-text']), rgb('#7c4dff'))).toBeGreaterThanOrEqual(3.5);
    // What a reply's time went to.
    const spent = themeLook(theme({ model: '#7cdd93', commands: '#5296ee' })).tokens;
    expect(spent['--time-model']).toBe('#7cdd93');
    expect(spent['--time-work']).toBe('#5296ee');
    // What it does not name stays theme.css's or follows the main colors.
    expect(tokens['--time-model']).toBeUndefined();
    expect(tokens['--success']).toBeUndefined();
    expect(themeLook(theme({})).tokens['--bubble-bg']).toBeUndefined();
  });

  it('follow the background, not the appearance it is chosen for', () => {
    expect(themeLook(theme({ background: '#fafafa', text: '#222222' })).base).toBe('light');
    expect(
      themeLook(theme({ background: '#101010', text: '#eeeeee' }, { mode: 'light' })).base,
    ).toBe('dark');
  });

  it('stay readable with colors that would hide everything', () => {
    for (let hue = 0; hue < 360; hue += 45)
      for (const value of [0.02, 0.2, 0.45, 0.7, 1]) {
        const same = toHex(fromHsv({ h: hue, s: 0.8, v: value }));
        const every = Object.fromEntries(
          ['accent', 'background', 'text', ...otherColors].map((key) => [key, same]),
        );
        const { tokens, shown } = themeLook(theme(every));
        const onBackground = (color: string) => contrast(rgb(color), rgb(shown.background));
        // Black or white alone reaches 4.5 on every color, whichever is further from it.
        expect(onBackground(shown.text), same).toBeGreaterThanOrEqual(4.5);
        expect(onBackground(tokens['--text-prose']), same).toBeGreaterThanOrEqual(4.5);
        expect(contrast(rgb(shown.text), rgb(shown.sidebar)), same).toBeGreaterThanOrEqual(4.4);
        expect(onBackground(shown.secondary), same).toBeGreaterThanOrEqual(3);
        for (const color of [shown.muted, tokens['--text-quiet']])
          expect(contrast(rgb(color), rgb(shown.sidebar)), same).toBeGreaterThanOrEqual(2.95);
        expect(onBackground(shown.danger), same).toBeGreaterThanOrEqual(3);
        expect(
          contrast(rgb(tokens['--accent-fg']), rgb(shown.accent)),
          same,
        ).toBeGreaterThanOrEqual(3.5);
        expect(contrast(rgb(shown.keyword), rgb(shown.code)), same).toBeGreaterThanOrEqual(3);
      }
  });

  it('keep a chat at work readable on a sidebar its muted text is named after', () => {
    const { tokens, shown } = themeLook(
      theme({ background: '#000000', text: '#ffffff', sidebar: '#646464', muted: '#646464' }),
    );
    const onSidebar = (color: string) => contrast(rgb(color), rgb(shown.sidebar));
    expect(onSidebar(shown.muted)).toBeGreaterThanOrEqual(2.95);
    expect(onSidebar(tokens['--text-quiet'])).toBeGreaterThanOrEqual(2.95);
  });

  it('stand further apart with more contrast, closer with less', () => {
    const at = (contrast?: number) => themeLook(theme({}, { contrast }));
    const ratio = (look: ReturnType<typeof at>) =>
      contrast(rgb(look.shown.muted), rgb(look.shown.background));
    expect(at(0)).toEqual(at());
    expect(ratio(at(1))).toBeGreaterThan(ratio(at()) + 1);
    expect(ratio(at(-1))).toBeLessThan(ratio(at()));
    expect(ratio(at(-1))).toBeGreaterThanOrEqual(4.5);
    const opacity = (look: ReturnType<typeof at>) =>
      Number(/\/ ([\d.]+)\)/.exec(look.tokens['--border'])![1]);
    expect(opacity(at(1))).toBeGreaterThan(opacity(at()));
    expect(opacity(at(-1))).toBeLessThan(opacity(at()));
  });

  it('keep a chart’s six series apart from each other', () => {
    for (const each of presets) {
      const { base, tokens } = themeLook(each);
      const series = [1, 2, 3, 4, 5, 6].map(
        (n) => tokens[`--viz-${n}`] ?? sheet[base][`--viz-${n}`],
      );
      expect(new Set(series).size, `${each.name} ${series}`).toBe(6);
    }
  });
});

describe('changing a theme', () => {
  const nord = presetTheme('nord')!;

  it('changes one color', () => {
    expect(withColor(nord, 'accent', '#ff0000')).toEqual({ ...nord.colors, accent: '#ff0000' });
    expect(withColor(nord, 'bubble', '#ff0000')).toEqual({ ...nord.colors, bubble: '#ff0000' });
  });

  it('lets a color go back to following the main ones', () => {
    expect(withColor(nord, 'sidebar', undefined).sidebar).toBeUndefined();
    // The main colors are always there.
    expect(withColor(nord, 'text', undefined).text).toBe(nord.colors.text);
  });

  it('lets go of what suited the old background, but not of the user’s own colors', () => {
    const changed = withColor(nord, 'background', '#101820');
    expect(changed.background).toBe('#101820');
    expect(changed.sidebar).toBeUndefined();
    expect(changed.code).toBeUndefined();
    expect(changed.string).toBe(nord.colors.string);
    const mine: Theme = {
      ...nord,
      id: 'mine',
      from: 'nord',
      colors: { ...nord.colors, sidebar: '#123456' },
    };
    expect(withColor(mine, 'background', '#101820').sidebar).toBe('#123456');
    expect(withColor(mine, 'background', '#101820').code).toBeUndefined();
  });

  it('brings back what came with its first background once it has that again', () => {
    const mine: Theme = { ...nord, id: 'mine', from: 'nord' };
    const changed = { ...mine, colors: withColor(mine, 'background', '#101820') };
    expect(withColor(changed, 'background', nord.colors.background)).toEqual(nord.colors);
    const own = { ...changed, colors: { ...changed.colors, sidebar: '#123456' } };
    expect(withColor(own, 'background', nord.colors.background)).toEqual({
      ...nord.colors,
      sidebar: '#123456',
    });
  });
});

describe('themes as text', () => {
  it('come back as they were copied', () => {
    const mine = theme({ sidebar: '#0a0a20' }, { contrast: 0.25, from: 'nord' });
    const { name, mode, colors, contrast } = mine;
    expect(readThemeText(themeText(mine))).toEqual({ name, mode, colors, contrast });
    expect(themeText(mine)).not.toContain('"id"');
    for (const each of presets)
      expect(readThemeText(themeText(each)), each.name).toEqual({
        name: each.name,
        mode: each.mode,
        colors: each.colors,
      });
  });

  it('may be written by hand or come from a chat', () => {
    const pasted = readThemeText(
      '```json\n{"colors":{"accent":"F80","background":"rgb(250 250 250)","text":"#222"}}\n```',
    );
    expect(pasted).toEqual({
      name: 'Imported theme',
      mode: 'light',
      colors: { accent: '#ff8800', background: '#fafafa', text: '#222222' },
    });
  });

  it('keep what can be read', () => {
    const pasted = readThemeText(
      JSON.stringify({
        name: ' Night\nshift ',
        mode: 'sideways',
        contrast: 9,
        colors: {
          accent: '#f80',
          background: '#111',
          text: '#eee',
          sidebar: 'url(https://example.com)',
          keyword: '#0af',
          unknown: '#fff',
        },
      }),
    );
    expect(pasted).toEqual({
      name: 'Night shift',
      mode: 'dark',
      colors: { accent: '#ff8800', background: '#111111', text: '#eeeeee', keyword: '#00aaff' },
    });
  });

  it('are refused without the three main colors', () => {
    for (const text of [
      '',
      'nord',
      '[]',
      'null',
      '{}',
      '{"colors":{"accent":"#fff","background":"#000"}}',
      '{"colors":{"accent":"#fff","background":"#000","text":"red"}}',
    ])
      expect(readThemeText(text), text).toBeUndefined();
  });
});
