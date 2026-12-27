// What the native window's port of the look (native/src/look, docs/MIGRATION-2.0.md, ticket 3) is
// compared with: the built-in themes, which it reads from here, and the tokens 1.x works out for
// them. Recorded in the port's folder, where a change of themes.ts shows as a difference:
//   UPDATE_NATIVE_LOOK=1 npx vitest run src/lib/native-look.test.ts
//
// Opt-in: the same for themes and settings made at random.
//   NATIVE_LOOK_CASES_OUT=<file.jsonl> npx vitest run src/lib/native-look.test.ts
//   NATIVE_LOOK_CASES=<file.jsonl> cargo test --manifest-path native/Cargo.toml look::differential -- --ignored
import { readFileSync, writeFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import {
  appearanceLook,
  appearanceText,
  readAppearance,
  type AppearanceSettings,
} from './appearance-settings';
import { toHex } from './colors';
import { lookOf, otherColors, presets, type Theme, type ThemeColors } from './themes';

const folder = new URL('../../native/src/look/', import.meta.url);

/** Compares a recorded file with what 1.x says now, or writes it again. */
function recorded(name: string, value: unknown) {
  const text = `${JSON.stringify(value, null, 1)}\n`;
  const file = new URL(name, folder);
  if (process.env.UPDATE_NATIVE_LOOK) writeFileSync(file, text);
  expect(readFileSync(file, 'utf8').replaceAll('\r\n', '\n')).toBe(text);
}

const look = (theme: Theme) => {
  const { base, tokens, shown } = lookOf(theme);
  return { theme, base, tokens, shown };
};

test('the native window has the built-in themes', () => {
  recorded('presets.json', presets);
});

test('the native window works out the tokens of the built-in themes alike', () => {
  const pulled = ['nord', 'black', 'sepia', 'github-light'].flatMap((id) => {
    const theme = presets.find((preset) => preset.id === id)!;
    return [-0.6, 0.6].map((contrast) => ({ ...theme, id: `${id} ${contrast}`, contrast }));
  });
  // Muted text as dark as its sidebar, which has to give way for a chat at work to be read there.
  const hidden = {
    ...presets.find((preset) => preset.id === 'black')!,
    id: 'muted as its sidebar',
    colors: {
      accent: '#c4e88c',
      background: '#000000',
      text: '#ffffff',
      sidebar: '#646464',
      muted: '#646464',
    },
  };
  recorded('looks.json', [...presets, ...pulled, hidden].map(look));
});

/** A seeded generator, so a run can be made again. */
function random(seed: number) {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const below = (n: number) => Math.floor(next() * n);
  const pick = <T>(items: readonly T[]): T => items[below(items.length)];
  return { next, below, pick, chance: (p: number) => next() < p };
}
type Random = ReturnType<typeof random>;

const color = (r: Random) =>
  r.chance(0.2)
    ? r.pick(['#000000', '#ffffff', '#808080', '#767676', '#111113'])
    : toHex({ r: r.below(256), g: r.below(256), b: r.below(256) });

function someTheme(r: Random, id: string): Theme {
  const colors: ThemeColors = { accent: color(r), background: color(r), text: color(r) };
  for (const key of otherColors) if (r.chance(0.35)) colors[key] = color(r);
  return {
    id,
    name: r.pick(['Mine', 'Nord copy', 'Late  night', 'Été']),
    mode: r.pick(['dark', 'light']),
    colors,
    ...(r.chance(0.6) ? { contrast: Math.round((r.next() * 2 - 1) * 100) / 100 } : {}),
    ...(r.chance(0.3) ? { from: r.pick(presets).id } : {}),
  };
}

/** Settings as a device might keep them, some of them by another release or by hand. */
function someSettings(r: Random): string {
  const value = (good: () => unknown) =>
    r.chance(0.08) ? r.pick([null, 'x', -5, 1e6, [], {}, true]) : good();
  const settings: Record<string, unknown> = { version: 1 };
  const own = Array.from({ length: r.below(4) }, (_, i) =>
    someTheme(r, `own-${r.below(4)}-${i % 2}`),
  );
  if (own.length) settings.own = value(() => own);
  const ids = [...presets.map((theme) => theme.id), ...own.map((theme) => theme.id), 'gone'];
  if (r.chance(0.7))
    settings.themes = value(() => ({
      ...(r.chance(0.7) ? { dark: value(() => r.pick(ids)) } : {}),
      ...(r.chance(0.7) ? { light: value(() => r.pick(ids)) } : {}),
    }));
  if (r.chance(0.5))
    settings.sizes = value(() => ({
      interface: value(() => 11 + r.below(10)),
      chat: value(() => 11 + r.below(18)),
      code: value(() => 9 + r.below(31) / 2),
    }));
  if (r.chance(0.4))
    settings.fonts = value(() => ({ interface: value(() => r.pick(['', 'system', 'Arial'])) }));
  if (r.chance(0.4)) settings.lineSpacing = value(() => 1.2 + r.below(13) / 10);
  if (r.chance(0.4)) settings.corners = value(() => r.below(9) / 4);
  if (r.chance(0.4)) settings.chatWidth = value(() => r.pick([0, 640, 820, 1000, 1400]));
  if (r.chance(0.4)) settings.zoom = value(() => r.pick([0.5, 0.9, 1, 1.25, 3]));
  if (r.chance(0.3)) settings.ligatures = value(() => r.chance(0.5));
  if (r.chance(0.3)) settings.sidebarMotion = value(() => r.chance(0.5));
  if (r.chance(0.3)) settings.resourceMeters = value(() => r.pick(['bars', 'button', 'compact']));
  if (r.chance(0.3)) settings.subchats = value(() => r.pick(['all', 'workflows', 'off']));
  return JSON.stringify(settings);
}

/** What the native window reaches another way: fonts, and the width of a whole window. */
function compared(settings: AppearanceSettings, mode: 'dark' | 'light') {
  const { base, tokens } = appearanceLook(settings, mode);
  const fonts = ['--font-sans', '--chat-font', '--font-mono', '--font-synthesis'];
  const kept = Object.entries(tokens).filter(
    ([name]) => !fonts.includes(name) && name !== '--code-ligatures',
  );
  return { base, tokens: Object.fromEntries(kept) };
}

const out = process.env.NATIVE_LOOK_CASES_OUT;
test.runIf(out)('records looks made at random', { timeout: 120_000 }, () => {
  const r = random(Number(process.env.NATIVE_LOOK_SEED ?? 1));
  const lines: string[] = [];
  for (let i = 0; i < 4000; i++) {
    const theme = someTheme(r, `theme-${i}`);
    lines.push(JSON.stringify({ rule: 'theme', ...look(theme) }));
    const saved = someSettings(r);
    const settings = readAppearance(saved);
    lines.push(
      JSON.stringify({
        rule: 'settings',
        saved,
        text: appearanceText(settings) ?? null,
        dark: compared(settings, 'dark'),
        light: compared(settings, 'light'),
      }),
    );
  }
  writeFileSync(out!, `${lines.join('\n')}\n`);
});
