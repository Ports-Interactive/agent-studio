import { describe, expect, it } from 'vitest';
import { appearanceLook, defaultAppearance, type AppearanceSettings } from './appearance-settings';
import { contrast, difference, parseColor } from './colors';
import { bundledFamilies } from './fonts';
import { frameBox, frameColors, framedFamilies, frameRules } from './frame-look';
import { screenDocument } from './screens';
import { presets, presetTheme, themeLook } from './themes';
import { visualizationDocument } from './visualizations';

const changed = (change: Partial<AppearanceSettings>): AppearanceSettings => ({
  ...defaultAppearance,
  ...change,
});
const rgb = (color: string) => parseColor(color)!;
const variables = (text: string): Record<string, string> =>
  Object.fromEntries(text.split(';').map((each) => each.split(':') as [string, string]));
/** The variables a page of the app's own look opens with. */
const own = (page: string) =>
  variables(/:root\{(color-scheme:.*?--viz-series-6:#[0-9a-f]{6})/.exec(page)![1]);

describe('a page in a frame', () => {
  it("holds the app's own look itself, the same in visuals and screens", () => {
    for (const theme of ['dark', 'light'] as const) {
      expect(frameColors(appearanceLook(defaultAppearance, theme))).toBeUndefined();
      const visual = own(visualizationDocument('', { theme }));
      expect(visual['color-scheme']).toBe(theme);
      expect(own(screenDocument('', 't', { id: 'a', title: 'A' }, { theme }))).toEqual(visual);
    }
    for (const kind of ['visual', 'screen'] as const)
      expect(frameRules(defaultAppearance, kind)).toBe('');
    expect(frameBox(1, true)).toBe('');
  });

  it("takes another theme's colors under the same names, where the app's own would be", () => {
    for (const theme of ['dark', 'light'] as const) {
      const mine = own(visualizationDocument('', { theme }));
      const colors = variables(
        frameColors(themeLook(presetTheme(theme === 'dark' ? 'graphite' : 'paper')!))!,
      );
      expect(Object.keys(colors)).toEqual(Object.keys(mine));
      for (const [name, color] of Object.entries(colors))
        if (name.startsWith('--') && name !== '--primary-foreground')
          expect(
            difference(rgb(color), rgb(mine[name])),
            `${theme} ${name}: ${color}, usually ${mine[name]}`,
          ).toBeLessThan(0.05);
    }
  });

  it('reads on the background of every theme', () => {
    for (const theme of presets.filter(({ id }) => id !== 'graphite' && id !== 'paper')) {
      const look = appearanceLook(
        changed({ themes: { dark: 'graphite', light: 'paper', [theme.mode]: theme.id } }),
        theme.mode,
      );
      const colors = variables(frameColors(look)!);
      const on = (name: string, ground: string) => contrast(rgb(colors[name]), rgb(ground));
      const { background } = look.shown;
      expect(colors['color-scheme'], theme.name).toBe(theme.mode);
      expect(on('--foreground', background), theme.name).toBeGreaterThanOrEqual(4.5);
      expect(on('--foreground', colors['--card']), theme.name).toBeGreaterThanOrEqual(4);
      expect(on('--muted-foreground', background), theme.name).toBeGreaterThanOrEqual(4.5);
      expect(on('--primary', background), theme.name).toBeGreaterThanOrEqual(3);
      expect(on('--primary-foreground', colors['--primary']), theme.name).toBeGreaterThanOrEqual(3);
      expect(colors['--border'], theme.name).toMatch(/^#[0-9a-f]{6}$/);
      expect(visualizationDocument('', { theme: 'dark', colors: frameColors(look) })).toContain(
        `:root{${frameColors(look)};--background:transparent`,
      );
    }
  });

  it('shows the fonts, spacing and corners chosen for its kind', () => {
    const settings = changed({
      fonts: { interface: 'Verdana', chat: 'Georgia', code: 'Consolas' },
      lineSpacing: 1.4,
      ligatures: false,
      corners: 0.5,
    });
    const visual = frameRules(settings, 'visual');
    const screen = frameRules(settings, 'screen');
    expect(visual).toMatch(/^body\{font-family:"Georgia", 'Geist Variable', [^{}]*sans-serif\}/);
    expect(screen).toMatch(/^body\{font-family:"Verdana", 'Geist Variable', [^{}]*sans-serif\}/);
    expect(visual).toContain('body{line-height:1.4}');
    expect(screen).not.toContain('line-height');
    for (const rules of [visual, screen]) {
      expect(rules).toContain('code,pre,kbd,samp{font-family:"Consolas", ');
      expect(rules).toContain('font-variant-ligatures:none');
      expect(rules).toContain('border-radius:4px');
    }
    // Chat text follows the interface's font until it has one of its own.
    expect(frameRules(changed({ fonts: { ...settings.fonts, chat: '' } }), 'visual')).toContain(
      'body{font-family:"Verdana"',
    );
  });

  it('takes a font of any name without leaving its style element', () => {
    const family = '</style><script>alert("1")</script>';
    const rules = frameRules(
      changed({ fonts: { interface: family, chat: '', code: family } }),
      'visual',
    );
    expect(rules).not.toContain('<');
    const page = visualizationDocument('<p>Mine</p>', { theme: 'dark', rules });
    expect(page.match(/<\/style>/g)).toHaveLength(2);
    expect(page).not.toContain('<script>');
    expect(
      screenDocument('', 't', { id: 'a', title: 'A' }, { theme: 'dark', rules }).match(/<script>/g),
    ).toHaveLength(1);
  });

  it('gets the files of every font the app brings', () => {
    expect([...framedFamilies].sort()).toEqual([...bundledFamilies].sort());
  });

  it('lays out narrower the larger it shows, to take the same room', () => {
    expect(frameBox(1.25)).toBe('width:80%;transform:scale(1.25);transform-origin:0 0');
    expect(frameBox(1.25, true)).toBe(
      'width:80%;height:80%;transform:scale(1.25);transform-origin:0 0',
    );
  });
});
