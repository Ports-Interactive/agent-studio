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
  openingLooks,
  readAppearance,
  removeTheme,
  settingTokens,
  textRoles,
  textSizes,
  themeFor,
  zoomSteps,
  type AppearanceSettings,
} from './appearance-settings';
import { presetTheme } from './themes';

const css = readFileSync('src/lib/theme.css', 'utf8');
const changed = (change: Partial<AppearanceSettings>): AppearanceSettings => ({
  ...defaultAppearance,
  ...change,
});
const again = (settings: AppearanceSettings) => readAppearance(appearanceText(settings) ?? null);

describe('saved appearance', () => {
  it("saves nothing while the look is the app's own, so a later release's look reaches it", () => {
    expect(appearanceText(defaultAppearance)).toBeUndefined();
    expect(readAppearance(null)).toEqual(defaultAppearance);
    expect(settingTokens(defaultAppearance)).toEqual({});
    for (const mode of ['dark', 'light'] as const)
      expect(appearanceLook(defaultAppearance, mode)).toMatchObject({ base: mode, tokens: {} });
  });

  it('saves only what differs and reads it back whole', () => {
    const settings = editTheme(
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
    const text = appearanceText(settings)!;
    expect(JSON.parse(text)).toEqual({
      version: 1,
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
    expect(again(settings)).toEqual(settings);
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
    expect(settings.themes).toEqual({ dark: 'mine', light: 'paper' });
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
      'Graphite copy',
      'Graphite copy 2',
      'Graphite copy 3',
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
    const nord = changed({ themes: { dark: 'nord', light: 'paper' } });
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
      getItem: (key: string) => (key === 'agent-studio.device-settings' ? (reloaded ?? null) : null),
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
    for (const reloaded of ['not JSON', '"x"', '[]', '{"values":{"a":1}}', '{"values":{},"copy":5}'])
      expect(opening(earlier, false, { handed: kept, reloaded }), reloaded).toEqual(paper);
    // Until the app keeps anything, what the browser kept shows, which the page copies over.
    expect(opening(kept, false, { handed: null })).toEqual(paper);
    expect(opening(kept, false, { handed: null, reloaded: dark })).toEqual(nord);
  });
});
