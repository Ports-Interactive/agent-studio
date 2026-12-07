import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { bundledFamilies, fontChoices, fontName, fontStack, measuredFonts } from './fonts';

const names = (choices: { name: string }[]) => choices.map(({ name }) => name);

describe('font choices', () => {
  it("lists the app's own font, the system's, the bundled ones, then this device's by name", () => {
    const installed = [
      { family: 'Verdana', mono: false },
      { family: 'Consolas', mono: true },
      { family: 'Aptos', mono: false },
    ];
    expect(names(fontChoices('interface', installed))).toEqual([
      'Geist',
      'System',
      'System serif',
      'Inter',
      'Atkinson Hyperlegible',
      'OpenDyslexic',
      'Source Serif',
      'Aptos',
      'Consolas',
      'Verdana',
    ]);
    expect(names(fontChoices('chat', []))[0]).toBe('Same as interface');
    // Code lines up only in a font whose letters have one width.
    expect(names(fontChoices('code', installed))).toEqual([
      'Geist Mono',
      'System',
      'JetBrains Mono',
      'Fira Code',
      'Consolas',
    ]);
  });

  it('lists a font once, however often the device names it or the app brings it', () => {
    const installed = [
      { family: 'Inter', mono: false },
      { family: 'inter', mono: false },
      { family: 'Inter Variable', mono: false },
      { family: 'Serif', mono: false },
      { family: 'Arial', mono: false },
      { family: 'ARIAL', mono: false },
    ];
    const choices = fontChoices('interface', installed);
    const listed = names(choices).map((name) => name.toLowerCase());
    expect(listed.filter((name) => name.startsWith('inter'))).toHaveLength(1);
    expect(listed.filter((name) => name === 'arial')).toHaveLength(1);
    // Each choice is kept under a family of its own, so a font named like a keyword gives way.
    const families = choices.map(({ family }) => family.toLowerCase());
    expect(new Set(families).size).toBe(families.length);
  });
});

describe('font stacks', () => {
  it('quotes a family and falls back to the font the app would show', () => {
    expect(fontStack('Comic Sans MS', 'interface')).toMatch(
      /^"Comic Sans MS", 'Geist Variable', .*sans-serif$/,
    );
    expect(fontStack('Consolas', 'code')).toMatch(/^"Consolas", 'Geist Mono Variable', .*monospace$/);
    // Chat text takes the letters its font lacks from the interface's, whatever that is.
    expect(fontStack('Georgia', 'chat')).toBe('"Georgia", var(--font-sans)');
  });

  it('keeps a name that would end its quotes, or the declaration, a name', () => {
    expect(fontStack('A"; color: red; "\\', 'chat')).toBe(
      '"A\\"; color: red; \\"\\\\", var(--font-sans)',
    );
    expect(fontStack('Two\nlines', 'chat')).toBe('"Two lines", var(--font-sans)');
  });

  it("shows the app's own fonts as theme.css declares them", () => {
    const css = readFileSync('src/lib/theme.css', 'utf8');
    const token = (name: string) =>
      new RegExp(`${name}:\\s+([^;]+);`).exec(css)![1].replace(/\s+/g, ' ');
    expect(token('--font-sans')).toBe('var(--font-brand)');
    expect(fontStack('', 'interface')).toBe(token('--font-brand'));
    expect(fontStack('', 'chat')).toBe(token('--chat-font'));
    expect(fontStack('', 'code')).toBe(token('--font-mono'));
  });

  it("shows the system's fonts by their keywords, and no serif for code", () => {
    expect(fontStack('system', 'interface')).toContain('system-ui');
    expect(fontStack('system', 'code')).toContain('ui-monospace');
    expect(fontStack('serif', 'chat')).toContain('ui-serif');
    expect(fontStack('serif', 'code')).toContain('ui-monospace');
  });

  it('names a choice as its picker does', () => {
    expect(fontName('', 'interface')).toBe('Geist');
    expect(fontName('', 'chat')).toBe('Same as interface');
    expect(fontName('', 'code')).toBe('Geist Mono');
    expect(fontName('Source Serif 4 Variable', 'chat')).toBe('Source Serif');
    expect(fontName('serif', 'chat')).toBe('System serif');
    expect(fontName('Papyrus', 'chat')).toBe('Papyrus');
    // Not a property every object has.
    expect(fontName('toString', 'chat')).toBe('toString');
  });
});

it('bundles every font it offers on every device', () => {
  const css = readFileSync('src/lib/fonts.css', 'utf8');
  const declared = [...css.matchAll(/@import '(@fontsource[^']+)'/g)].map((match) => {
    const file = match[1].endsWith('.css') ? match[1] : `${match[1]}/index.css`;
    return readFileSync(`node_modules/${file}`, 'utf8');
  });
  for (const family of ['Geist Variable', 'Geist Mono Variable', ...bundledFamilies])
    expect([css, ...declared].join('\n')).toContain(`font-family: '${family}'`);
});

it("tells a device's fonts by text measuring differently in them", () => {
  // This device has Georgia, which is its serif, and Consolas; anything else shows the fallback.
  const widths: Record<string, number> = { monospace: 100, serif: 90, 'sans-serif': 80 };
  const own: Record<string, number> = { Georgia: 90, Consolas: 103 };
  const width = (family: string) => {
    const [, name, fallback] = /^(?:"([^"]+)", )?(.+)$/.exec(family)!;
    return own[name] ?? widths[fallback];
  };
  expect(measuredFonts(width)).toEqual([
    { family: 'Georgia', mono: false },
    { family: 'Consolas', mono: true },
  ]);
});
