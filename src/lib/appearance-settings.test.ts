import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  addTheme,
  appearanceLook,
  appearanceText,
  copyTheme,
  defaultAppearance,
  editTheme,
  isOwn,
  newerText,
  openingLooks,
  readAppearance,
  rowsText,
  removeTheme,
  settingTokens,
  textRoles,
  textSizes,
  themeFor,
  zoomSteps,
  withRows,
  mergedAppearance,
  type AppearanceSettings,
} from './appearance-settings';
import { firstWays, rowTemplates, waysThere } from './row-ways';
import { defaultTheme, lookOf, presetTheme, sheetTheme } from './themes';

const css = readFileSync('src/lib/theme.css', 'utf8');
const template = (name: string) => rowTemplates.find((own) => own.name === name)!.ways;
const changed = (change: Partial<AppearanceSettings>): AppearanceSettings => ({
  ...defaultAppearance,
  ...change,
});
const again = (settings: AppearanceSettings) =>
  readAppearance(
    appearanceText(settings) ?? null,
    rowsText(settings) ?? null,
    newerText(settings) ?? null,
  );

/** The settings as a page of 2.0.5 has them, which makes something else of what it does not know of the rows. */
function there(settings: AppearanceSettings): AppearanceSettings {
  const { ways, colors } = settings.ownRows;
  const ownRows = {
    ...(ways && { ways: waysThere(ways) }),
    ...(colors && { colors: waysThere({ ...firstWays, colors }).colors }),
  };
  return withRows({ ...settings, ownRows }, waysThere(settings.rows));
}

describe('saved appearance', () => {
  it("saves nothing while the look is the app's own, so a later release's look reaches it", () => {
    expect(appearanceText(defaultAppearance)).toBeUndefined();
    expect(rowsText(defaultAppearance)).toBeUndefined();
    expect(readAppearance(null)).toEqual(defaultAppearance);
    expect(settingTokens(defaultAppearance)).toEqual({});
    for (const mode of ['dark', 'light'] as const)
      expect(appearanceLook(defaultAppearance, mode)).toEqual(
        lookOf(presetTheme(defaultTheme[mode])!),
      );
  });

  it('saves only what differs and reads it back whole', () => {
    const changes = editTheme(
      changed({
        themes: { dark: 'nord', light: 'paper' },
        fonts: { interface: '', chat: 'Georgia', code: '' },
        sizes: { interface: 13, chat: 17, code: 12.5 },
        chatWidth: 0,
        corners: 0,
        ligatures: false,
        zoom: 1.25,
        sidebarMotion: false,
        resourceMeters: 'button',
        subchats: 'workflows',
      }),
      'light',
      { color: ['accent', '#aa3355'], contrast: 0.5 },
      'mine',
    );
    const settings = withRows(changes, { ...firstWays, mark: ['edge'], power: 80 });
    const text = appearanceText(settings)!;
    expect(JSON.parse(text)).toEqual({
      version: 2,
      themes: { dark: 'nord', light: 'mine' },
      own: [expect.objectContaining({ id: 'mine', name: 'Paper copy', from: 'paper' })],
      fonts: { chat: 'Georgia' },
      sizes: { chat: 17 },
      ligatures: false,
      chatWidth: 0,
      corners: 0,
      zoom: 1.25,
      sidebarMotion: false,
      resourceMeters: 'button',
      subchats: 'workflows',
    });
    // By itself: a tab left open on a release without it would leave it out of what it saves.
    expect(JSON.parse(rowsText(settings)!)).toEqual({ version: 2, mark: ['edge'], power: 80 });
    expect(again(settings)).toEqual(settings);
  });

  it("keeps the rows the user made themselves beside a template's", () => {
    const own = { ...firstWays, power: 90, colors: { ...firstWays.colors, bad: 'pink' as const } };
    const made = withRows(defaultAppearance, own);
    expect(JSON.parse(rowsText(made)!)).toMatchObject({ power: 90, colors: { bad: 'pink' } });
    expect(JSON.parse(rowsText(made)!)).not.toHaveProperty('own');
    const quiet = again(withRows(again(made), template('Quiet')));
    expect(quiet.rows).toEqual(template('Quiet'));
    expect(quiet.ownRows).toEqual({ ways: own, colors: own.colors });
    // Reset as well.
    const first = again(withRows(quiet, firstWays));
    expect(first.rows).toEqual(firstWays);
    expect(again(withRows(first, first.ownRows.ways!)).rows).toEqual(own);
    expect(appearanceText(first)).toBeUndefined();
  });

  it('takes in what another tab changed beside what was changed here', () => {
    const here = withRows(defaultAppearance, { ...firstWays, power: 90 });
    const there = changed({ corners: 2, sizes: { ...defaultAppearance.sizes, chat: 17 } });
    const both = mergedAppearance(defaultAppearance, here, there);
    expect(both).toEqual({ ...there, rows: here.rows, ownRows: here.ownRows });
    // Of the same setting each part by itself, and of one part what was chosen here.
    const sizes = (more: object) => changed({ sizes: { ...defaultAppearance.sizes, ...more } });
    expect(mergedAppearance(defaultAppearance, sizes({ code: 14, chat: 16 }), there).sizes).toEqual(
      {
        interface: 13,
        chat: 16,
        code: 14,
      },
    );
    // What was changed back there goes back here too.
    expect(mergedAppearance(there, there, defaultAppearance)).toEqual(defaultAppearance);
    expect(mergedAppearance(here, { ...here, corners: 0 }, defaultAppearance)).toEqual(
      changed({ corners: 0 }),
    );
  });

  it('takes in each theme by itself', () => {
    const own = (id: string, name = id, more = {}) => ({
      ...presetTheme('nord')!,
      id,
      name,
      ...more,
    });
    const themes = (...own: AppearanceSettings['own']) => changed({ own });
    const names = (one: AppearanceSettings, other: AppearanceSettings, was = both) =>
      mergedAppearance(was, one, other).own.map(({ name }) => name);
    const both = themes(own('day'), own('autumn'));
    // One is deleted here as the other gets another name there.
    expect(names(themes(own('day')), themes(own('day', 'Noon'), own('autumn')))).toEqual(['Noon']);
    expect(names(themes(own('day', 'Noon'), own('autumn')), themes(own('day')))).toEqual(['Noon']);
    // Each of them gets one, and each place makes one.
    const [here, there] = [own('here'), own('there')];
    expect(
      names(
        themes(own('day', 'Noon'), own('autumn'), here),
        themes(own('day'), own('autumn', 'Fall'), there),
      ),
    ).toEqual(['Noon', 'Fall', 'there', 'here']);
    // Of the same theme each part by itself, and what was changed since comes back.
    const one = mergedAppearance(
      both,
      themes(own('day', 'Noon'), own('autumn')),
      themes(own('day', 'day', { contrast: 0.7 })),
    );
    expect(one.own).toEqual([own('day', 'Noon', { contrast: 0.7 })]);
    expect(names(themes(own('day')), themes(own('day'), own('autumn', 'Fall')))).toEqual([
      'day',
      'Fall',
    ]);
  });

  it('deletes a theme for good, in whatever order its parts are kept', () => {
    // What was changed of it comes last, and stands before what it was made from once it is read again.
    const made = editTheme(defaultAppearance, 'dark', { contrast: 0.4 }, 'mine');
    const kept = again(made);
    expect(JSON.stringify(kept.own)).not.toBe(JSON.stringify(made.own));
    expect(kept).toEqual(made);
    expect(mergedAppearance(made, removeTheme(made, 'mine'), kept)).toEqual(defaultAppearance);
  });

  it('chooses no theme that another tab deleted', () => {
    const own = [{ ...presetTheme('nord')!, id: 'day' }];
    const both = changed({ own });
    const here = changed({ own, themes: { dark: 'day', light: 'paper' } });
    const merged = mergedAppearance(both, here, changed({ corners: 2 }));
    expect(merged.themes).toEqual({ dark: defaultAppearance.themes.dark, light: 'paper' });
    expect(merged).toMatchObject({ own: [], corners: 2 });
  });

  it("keeps what is one's own of the rows in both of two tabs", () => {
    // Here they are made by hand, and there a color of them is another.
    const here = withRows(defaultAppearance, { ...firstWays, power: 90 });
    const colors = { ...firstWays.colors, bad: 'pink' as const };
    const there = withRows(defaultAppearance, { ...firstWays, colors });
    const merged = mergedAppearance(defaultAppearance, here, there);
    const ways = { ...firstWays, power: 90, colors };
    expect(merged.rows).toEqual(ways);
    expect(merged.ownRows).toEqual({ ways, colors });
    expect(again(merged)).toEqual(merged);
  });

  it('keeps the rows of whoever changed what a release before had for them', () => {
    const rows = (saved: object, own?: object) =>
      readAppearance(JSON.stringify({ version: 1, ...saved }), own ? JSON.stringify(own) : null)
        .rows;
    expect(rows({ corners: 2 })).toEqual(firstWays);
    expect(rows({ atWork: 'off', colouredRows: false })).toMatchObject({
      work: ['soft', 'faded'],
      mark: [],
    });
    // Once they chose among the ways, those are what counts.
    expect(rows({ atWork: 'off' }, { work: ['white'] })).toEqual({
      ...firstWays,
      work: ['white'],
    });
    expect(readAppearance('{"atWork":"off"}', 'not json').rows).toMatchObject({
      work: ['soft', 'faded'],
    });
  });

  // Such a page may still be open in another tab, or come from a computer that has yet to be updated.
  // It begins with the two themes theme.css holds, so it says nothing of them as it saves.
  it('loses nothing to a page of a release that begins with other themes and knows no mint', () => {
    const mint = template('Mint');
    const colors = { ...presetTheme('nord')!.colors, model: '#112233', commands: '#445566' };
    const mine = { ...presetTheme('nord')!, id: 'mine', name: 'Mine', colors };
    const { model: _, commands: _commands, ...known } = colors;
    const settings = withRows(changed({ themes: sheetTheme, own: [mine] }), mint);
    const kept = newerText(settings)!;
    expect(again(settings)).toEqual(settings);
    // What it makes of both texts as it saves something of its own, as 2.0.5 did.
    const rowsThere = { work: ['sweep'], colors: { work: 'green', done: 'blue' } };
    const saved = (there: object = {}, rows: object = rowsThere) =>
      readAppearance(
        JSON.stringify({ own: [{ ...mine, colors: known }], ...there, version: 1 }),
        JSON.stringify({ ...rows, version: 1 }),
        kept,
      );
    expect(saved()).toEqual(settings);
    // Whatever was changed there stays, beside what comes back.
    const more = saved({ corners: 2 }, { ...rowsThere, power: 75 });
    expect(more).toMatchObject({ corners: 2, themes: settings.themes, own: [mine] });
    expect(more.rows).toEqual({ ...mint, power: 75 });
    expect(saved({ themes: { dark: 'nord' } }).themes).toEqual({ dark: 'nord', light: 'paper' });
    const accent = { ...known, accent: '#ff8800' };
    expect(saved({ own: [{ ...mine, colors: accent }] }).own).toEqual([
      { ...mine, colors: { ...colors, accent: '#ff8800' } },
    ]);
    // One that was deleted there stays so, and so does one that was made.
    expect(saved({ own: [] }).own).toEqual([]);
    const made = { ...presetTheme('nord')!, id: 'made' };
    expect(saved({ own: [made] }).own).toEqual([made]);
    // How names at work look is one choice, and the color of what works is part of it.
    for (const chosen of [
      { ...rowsThere, work: ['white'] },
      { ...rowsThere, colors: { work: 'lime', done: 'blue' } },
    ]) {
      const { rows } = saved({}, chosen);
      expect(rows).toMatchObject({ work: chosen.work, colors: { work: chosen.colors.work } });
      expect([rows.colors.name, rows.colors.sweep]).toEqual([undefined, undefined]);
    }
    // Another template was chosen there, and no rows are left as one's own that nobody made.
    const quiet = saved({}, JSON.parse(rowsText(withRows(there(settings), template('Quiet')))!));
    expect(quiet.rows).toEqual(template('Quiet'));
    expect(quiet.ownRows).toEqual({});
  });

  // It leaves out its own first themes, also where its user chose one of them in the place of another.
  it('has the theme such a page begins with where that took the place of the one chosen here', () => {
    const themes = (there: object | null, chosen: object) =>
      readAppearance(
        there && JSON.stringify({ version: 1, corners: 0.4, ...there }),
        null,
        newerText(changed({ themes: { ...defaultTheme, ...chosen } })) ?? null,
      ).themes;
    const nord = { dark: 'nord', light: 'paper' };
    expect(themes({}, nord)).toEqual(sheetTheme);
    expect(themes({ themes: { dark: 'nord' } }, nord)).toEqual(nord);
    expect(themes({ themes: { light: 'sepia' } }, nord)).toEqual({
      dark: 'graphite',
      light: 'sepia',
    });
    expect(themes({}, { dark: 'nord' })).toEqual({ dark: 'graphite', light: defaultTheme.light });
    // With nothing else to say it leaves no text at all.
    expect(themes(null, nord)).toEqual(sheetTheme);
    expect(themes(null, sheetTheme)).toEqual(sheetTheme);
    // Where none was chosen the app's own look is a new one.
    expect(themes({}, {})).toEqual(defaultTheme);
    expect(themes(null, {})).toEqual(defaultTheme);
  });

  // It makes something else of them, and leaves out what is the same as what shows.
  it("keeps the rows of one's own that such a page does not know", () => {
    const colors = { ...firstWays.colors, asks: 'mint' as const };
    const made = withRows(defaultAppearance, { ...firstWays, colors });
    for (const shown of [firstWays, template('Quiet'), template('Mint')]) {
      const settings = withRows(made, shown);
      expect(settings.ownRows).toEqual({ ways: made.rows, colors });
      const saved = (rows: AppearanceSettings) =>
        readAppearance(
          JSON.stringify({ version: 1, corners: 2 }),
          rowsText(rows)?.replace('"version":2', '"version":1') ?? null,
          newerText(settings),
        );
      expect(saved(there(settings))).toEqual({ ...settings, corners: 2 });
      // So they are as another template is chosen there, or something is made of the rows.
      const lamps = saved(withRows(there(settings), template('Lamps')));
      expect([lamps.rows, lamps.ownRows]).toEqual([template('Lamps'), settings.ownRows]);
      const own = saved(withRows(there(settings), { ...waysThere(shown), reach: 90 }));
      expect(own.rows).toEqual({ ...shown, reach: 90 });
      expect(own.ownRows).toEqual({ ways: own.rows, colors });
    }
  });

  // The storage can be full, or the page closed, between any two of its texts.
  it('loses nothing where a save of its own ends halfway', () => {
    const mint = withRows(
      changed({ themes: { dark: 'graphite', light: 'leaf-light' } }),
      template('Mint'),
    );
    // An older page saved last, and then this one something of its own.
    const [text, rows, newer] = [
      JSON.stringify({ version: 1, corners: 0 }),
      JSON.stringify({ version: 1, work: ['sweep'], colors: { work: 'green', done: 'blue' } }),
      newerText(mint)!,
    ];
    const before = readAppearance(text, rows, newer);
    expect(before).toEqual({ ...mint, corners: 0 });
    const colors = { ...before.rows.colors, work: 'pink' as const };
    const after = withRows({ ...before, corners: 2 }, { ...before.rows, colors });
    expect(readAppearance(appearanceText(after)!, rows, newer)).toEqual({ ...before, corners: 2 });
    expect(readAppearance(appearanceText(after)!, rowsText(after)!, newer)).toEqual(after);
    expect(readAppearance(appearanceText(after)!, rowsText(after)!, newerText(after)!)).toEqual(
      after,
    );
    // What this one takes back is not brought back by what was kept for older ones.
    const back = { ...before, themes: defaultTheme };
    expect(readAppearance(appearanceText(back)!, rows, newer)).toEqual(back);
  });

  it('brings back each color of the rows by itself that such a page does not know', () => {
    const colors = { ...firstWays.colors, asks: 'aqua' as const, bad: 'mint' as const };
    const settings = withRows(defaultAppearance, { ...firstWays, colors });
    const saved = (rows: object) =>
      readAppearance(null, JSON.stringify({ version: 1, ...rows }), newerText(settings)!).rows;
    expect(saved({}).colors).toEqual(colors);
    expect(saved({ colors: { bad: 'orange' } }).colors).toEqual({ ...colors, bad: 'orange' });
    expect(saved({ colors: { work: 'lime' } }).colors).toEqual({ ...colors, work: 'lime' });
  });

  it('keeps nothing twice where nothing would be lost to an older release', () => {
    expect(newerText(defaultAppearance)).toBeUndefined();
    const settings = withRows(changed({ corners: 2 }), { ...firstWays, power: 90 });
    expect(newerText(settings)).toBeUndefined();
    const themes = (own: object) => newerText(changed({ themes: { ...defaultTheme, ...own } }));
    expect(themes({ dark: 'nord' })).toBeDefined();
    expect(themes({ light: 'paper' })).toBeDefined();
    expect(newerText(copyTheme(defaultAppearance, 'dark', 'mine'))).toBeDefined();
  });

  it("shows the app's own look for each value it cannot read, and keeps the others", () => {
    expect(readAppearance('not json')).toEqual(defaultAppearance);
    expect(readAppearance('[1, 2]')).toEqual(defaultAppearance);
    expect(
      readAppearance(
        JSON.stringify({
          version: 9,
          themes: { dark: 'a theme of a later release', light: 4 },
          own: 'none',
          fonts: { chat: 'Georgia', code: 12 },
          sizes: { interface: 400, chat: 'large', code: 1 },
          corners: null,
          chatWidth: -5,
          sidebarMotion: 'never',
          resourceMeters: 'hologram',
          subchats: 'some',
          hologram: true,
        }),
        '["grey"]',
      ),
    ).toEqual(
      changed({
        fonts: { interface: '', chat: 'Georgia', code: '' },
        sizes: {
          interface: textSizes.interface.most,
          chat: textSizes.chat.usual,
          code: textSizes.code.least,
        },
        chatWidth: 0,
      }),
    );
  });

  it('leaves out only the themes it cannot read', () => {
    const mine = {
      id: 'mine',
      name: 'Mine',
      mode: 'dark',
      colors: { accent: '#ff8800', background: '#101010', text: '#f0f0f0' },
    };
    const settings = readAppearance(
      JSON.stringify({
        themes: { dark: 'mine', light: 'mine' },
        own: [
          { id: 'broken', name: 'Broken', mode: 'dark', colors: { accent: 'red-ish' } },
          mine,
          { ...mine, name: 'Same id again' },
          { ...mine, id: 'nord', name: 'A built-in one' },
        ],
      }),
    );
    expect(settings.own).toEqual([mine]);
    // A dark theme never shows as the light one.
    expect(settings.themes).toEqual({ dark: 'mine', light: defaultTheme.light });
  });
});

describe("the user's own themes", () => {
  it('edits a built-in theme as a copy, then that copy in place', () => {
    const nord = changed({ themes: { dark: 'nord', light: 'paper' } });
    const first = editTheme(nord, 'dark', { color: ['accent', '#ff8800'] }, 'one');
    expect(themeFor(first, 'dark')).toMatchObject({ id: 'one', name: 'Nord copy', from: 'nord' });
    expect(presetTheme('nord')!.colors.accent).not.toBe('#ff8800');

    const second = editTheme(first, 'dark', { color: ['text', '#ffffff'], name: 'Ice' }, 'two');
    expect(second.own).toHaveLength(1);
    expect(themeFor(second, 'dark')).toMatchObject({ id: 'one', name: 'Ice', from: 'nord' });
    expect(themeFor(second, 'dark').colors.accent).toBe('#ff8800');
    expect(isOwn(second, 'one')).toBe(true);
    expect(isOwn(second, 'nord')).toBe(false);
  });

  it('names copies apart, numbering a copy of a copy and keeping a year', () => {
    let settings = copyTheme(defaultAppearance, 'dark', 'a');
    settings = copyTheme(settings, 'dark', 'b');
    settings = copyTheme(settings, 'dark', 'c');
    expect(settings.own.map(({ name }) => name)).toEqual([
      'Leaf Dark copy',
      'Leaf Dark copy 2',
      'Leaf Dark copy 3',
    ]);
    settings = editTheme(settings, 'dark', { name: 'Winter 2026' }, 'unused');
    settings = copyTheme(settings, 'dark', 'd');
    expect(themeFor(settings, 'dark').name).toBe('Winter 2026 2');
    // One that comes with a built-in theme's name, as a copy of its text does, is numbered too.
    const { id: _, ...nord } = presetTheme('nord')!;
    expect(themeFor(addTheme(settings, nord, 'e'), 'dark')).toEqual({
      ...nord,
      id: 'e',
      name: 'Nord 2',
    });
  });

  it('drops a contrast set back to the usual one', () => {
    const more = editTheme(defaultAppearance, 'dark', { contrast: 1 }, 'a');
    expect(themeFor(more, 'dark').contrast).toBe(1);
    expect(themeFor(editTheme(more, 'dark', { contrast: 0 }, 'b'), 'dark')).not.toHaveProperty(
      'contrast',
    );
  });

  it('gives its place back to the theme it began as when it is removed', () => {
    const nord = changed({ themes: { ...defaultTheme, dark: 'nord' } });
    const copied = copyTheme(nord, 'dark', 'a');
    expect(removeTheme(copied, 'a')).toEqual(nord);
    // One that began as none, or that shows nowhere, leaves the rest alone.
    const added = addTheme(
      nord,
      {
        name: 'Pasted',
        mode: 'light',
        colors: { accent: '#0055aa', background: '#ffffff', text: '#111111' },
      },
      'b',
    );
    expect(added.themes).toEqual({ dark: 'nord', light: 'b' });
    expect(removeTheme(added, 'b')).toEqual(nord);
    expect(removeTheme(added, 'nord')).toBe(added);
  });
});

describe('what the settings write over theme.css', () => {
  it('writes only tokens theme.css declares', () => {
    const everything = changed({
      fonts: { interface: 'Verdana', chat: 'Georgia', code: 'Consolas' },
      sizes: { interface: 15, chat: 18, code: 15 },
      lineSpacing: 2,
      ligatures: false,
      chatWidth: 1080,
      corners: 0.5,
    });
    const tokens = settingTokens(everything);
    expect(tokens).toMatchObject({
      '--text-scale': '1.15384615',
      '--chat-scale': '1.28571429',
      '--code-scale': '1.2',
      '--leading-prose': '2',
      '--code-ligatures': 'none',
      '--chat-width': '1080px',
      '--radius-scale': '0.5',
      '--font-synthesis': 'weight style',
    });
    for (const name of Object.keys(tokens)) expect(css, name).toMatch(new RegExp(`${name}:\\s`));
    expect(settingTokens(changed({ chatWidth: 0 }))).toEqual({ '--chat-width': '100vw' });
  });

  it('gives each size whole, as an engine works it out', () => {
    const scales = { interface: '--text-scale', chat: '--chat-scale', code: '--code-scale' };
    for (const role of textRoles)
      for (let size = textSizes[role].least; size <= textSizes[role].most; size += 0.5) {
        const sizes = { ...defaultAppearance.sizes, [role]: size };
        const scale = settingTokens(changed({ sizes }))[scales[role]] ?? '1';
        expect(Math.fround(textSizes[role].usual * Number(scale)), `${role} ${size}`).toBe(size);
      }
  });

  it("counts from theme.css's own sizes, line height, width and corners", () => {
    const value = (name: string) => new RegExp(`${name}: ([^;]+);`).exec(css)![1];
    expect(value('--text-base')).toBe(`calc(${textSizes.interface.usual}px * var(--text-scale))`);
    expect(value('--chat-size')).toBe(`calc(${textSizes.chat.usual}px * var(--chat-scale))`);
    expect(value('--code-size')).toBe(`calc(${textSizes.code.usual}px * var(--code-scale))`);
    expect(Number(value('--leading-prose'))).toBe(defaultAppearance.lineSpacing);
    expect(value('--chat-width')).toBe(`${defaultAppearance.chatWidth}px`);
    expect(Number(value('--radius-scale'))).toBe(defaultAppearance.corners);
    for (const role of textRoles)
      expect(textSizes[role].least < textSizes[role].usual && textSizes[role].usual).toBeLessThan(
        textSizes[role].most,
      );
    expect(zoomSteps).toContain(defaultAppearance.zoom);
    expect([...zoomSteps].sort((a, b) => a - b)).toEqual(zoomSteps);
  });
});

describe('before the app has loaded', () => {
  const script = /<script>([\s\S]*?)<\/script>/.exec(readFileSync('src/app.html', 'utf8'))![1];
  /**
   * What the script in app.html shows with this kept on the device: in the browser's storage, or
   * as the desktop app hands it over (`handed`), which a reload of the window keeps in the
   * session's storage (`reloaded`, src/lib/device-storage.ts).
   */
  function opening(
    saved: Record<string, string> | undefined,
    systemLight = false,
    { handed, reloaded }: { handed?: Record<string, string> | null; reloaded?: string } = {},
  ) {
    const style: Record<string, string> = {};
    const root = {
      dataset: {} as { theme?: string },
      style: Object.assign(style, {
        setProperty: (name: string, value: string) => void (style[name] = value),
      }),
    };
    const bar = { content: '' };
    const storage = {
      getItem: (key: string) => {
        if (!saved) throw new Error('Storage is unavailable.');
        return saved[key] ?? null;
      },
    };
    const page = { documentElement: root, querySelector: () => bar };
    const media = () => ({ matches: systemLight });
    const window = handed === undefined ? {} : { __AGENT_STUDIO_SETTINGS__: { values: handed } };
    const session = {
      getItem: (key: string) =>
        key === 'agent-studio.device-settings' ? (reloaded ?? null) : null,
    };
    new Function('localStorage', 'sessionStorage', 'window', 'matchMedia', 'document', script)(
      storage,
      session,
      window,
      media,
      page,
    );
    expect(style['--bg']).toBe(style.backgroundColor);
    expect(bar.content).toBe(style.backgroundColor);
    return [root.dataset.theme, style.backgroundColor];
  }
  const shows = (settings: AppearanceSettings, mode: 'dark' | 'light') => {
    const { base, shown } = appearanceLook(settings, mode);
    return [base, shown.background];
  };

  it("shows the app's own background until something else is chosen", () => {
    const own = {
      dark: shows(defaultAppearance, 'dark'),
      light: shows(defaultAppearance, 'light'),
    };
    expect(opening({})).toEqual(own.dark);
    expect(opening(undefined)).toEqual(own.dark);
    expect(opening({ 'agent-studio.theme': 'light' })).toEqual(own.light);
    expect(opening({ 'agent-studio.theme': 'system' })).toEqual(own.dark);
    expect(opening({ 'agent-studio.theme': 'system' }, true)).toEqual(own.light);
    expect(opening({ 'agent-studio.opening-looks': 'not JSON' })).toEqual(own.dark);
  });

  it('shows the background of the theme chosen for the appearance that shows', () => {
    // A dark background chosen for Light shows as the dark look it is.
    const settings = editTheme(
      changed({ themes: { dark: 'nord', light: 'paper' } }),
      'light',
      { color: ['background', '#201a30'] },
      'mine',
    );
    const saved = { 'agent-studio.opening-looks': openingLooks(settings) };
    expect(opening(saved)).toEqual(['dark', presetTheme('nord')!.colors.background]);
    expect(opening({ ...saved, 'agent-studio.theme': 'light' })).toEqual(['dark', '#201a30']);
    expect(opening({ ...saved, 'agent-studio.theme': 'system' }, true)).toEqual([
      'dark',
      '#201a30',
    ]);
  });

  it('shows what the desktop app handed over, or what a reload of its window kept', () => {
    const settings = changed({ themes: { dark: 'nord', light: 'paper' } });
    const kept = {
      'agent-studio.theme': 'light',
      'agent-studio.opening-looks': openingLooks(settings),
    };
    const paper = ['light', presetTheme('paper')!.colors.background];
    const nord = ['dark', presetTheme('nord')!.colors.background];
    // The browser's own storage, which an earlier release kept, no longer counts.
    const earlier = { 'agent-studio.theme': 'dark' };
    expect(opening(earlier, false, { handed: kept })).toEqual(paper);
    expect(opening(undefined, false, { handed: kept })).toEqual(paper);
    const dark = JSON.stringify({ values: { ...kept, 'agent-studio.theme': 'dark' }, changed: [] });
    expect(opening(earlier, false, { handed: kept, reloaded: dark })).toEqual(nord);
    // A copy of the session that cannot be read leaves what was handed over.
    for (const reloaded of [
      'not JSON',
      '"x"',
      '[]',
      '{"values":{"a":1}}',
      '{"values":{},"copy":5}',
    ])
      expect(opening(earlier, false, { handed: kept, reloaded }), reloaded).toEqual(paper);
    // Until the app keeps anything, what the browser kept shows, which the page copies over.
    expect(opening(kept, false, { handed: null })).toEqual(paper);
    expect(opening(kept, false, { handed: null, reloaded: dark })).toEqual(nord);
  });
});
