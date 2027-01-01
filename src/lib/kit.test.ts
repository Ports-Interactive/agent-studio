import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { appearanceLook, defaultAppearance, type AppearanceSettings } from './appearance-settings';
import { kitHead, kitTokens, kitVariables, usesKit } from './kit';
import icons from './kit/icons.json';
import inPixels from './kit/icons-in-pixels.json';
import { everyOf, squarify, through, ticks } from './kit/kit.js';
import { frameKey } from './frame-look';
import { screenDocument, screenTheme } from './screens';
import { visualizationDocument } from './visualizations';

// Vitest reads no sheet that a module imports.
const sheet = (name: string) => readFileSync(`src/lib/kit/${name}`, 'utf8').replace(/\r/g, '');
const [styles, pixels] = [sheet('kit.css'), sheet('pixels.css')];

const shown = (change: Partial<AppearanceSettings> = {}, mode: 'dark' | 'light' = 'dark') => {
  const settings = { ...defaultAppearance, ...change };
  return { settings, look: appearanceLook(settings, mode) };
};
const variables = (text: string): Record<string, string> =>
  Object.fromEntries(
    text.split(';').map((each) => {
      const at = each.indexOf(':');
      return [each.slice(0, at), each.slice(at + 1)];
    }),
  );
const screen = { id: 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa', title: 'Road' };

/** How much a selector weighs, as [ids, classes, elements] but for `::before` and the like. */
function weight(selector: string): [number, number, number] {
  let text = selector;
  const without = (name: string) => {
    for (let at = text.indexOf(`:${name}(`); at >= 0; at = text.indexOf(`:${name}(`)) {
      let [end, depth] = [at + name.length + 2, 1];
      for (; depth; end++) depth += text[end] === '(' ? 1 : text[end] === ')' ? -1 : 0;
      const within = text.slice(at + name.length + 2, end - 1);
      text = text.slice(0, at) + (name === 'where' ? '' : heaviest(within)) + text.slice(end);
    }
  };
  without('where');
  without('is');
  const count = (pattern: RegExp) => (text.match(pattern) ?? []).length;
  text = text.replace(/::[a-z-]+(\([^)]*\))?/g, '');
  return [
    count(/#[\w-]+/g),
    count(/\.[\w-]+|\[[^\]]*\]|:[a-z-]+/g),
    count(/(^|[\s>+~])[a-z][\w-]*/g),
  ];
}
/** The parts of a list of selectors, but for the commas within parentheses. */
function each(list: string): string[] {
  const parts = [''];
  let depth = 0;
  for (const sign of list) {
    if (sign === '(') depth++;
    if (sign === ')') depth--;
    if (sign === ',' && !depth) parts.push('');
    else parts[parts.length - 1] += sign;
  }
  return parts.map((part) => part.trim());
}
const heaviest = (list: string) => each(list).sort((a, b) => weight(b)[1] - weight(a)[1])[0];
/** The selectors of a sheet. */
const selectors = (sheet: string) =>
  [...sheet.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/([^{}]+)\{(?=[^{}]*\})/g)]
    .map(([, list]) => list.trim())
    .filter((list) => !/^(@|from|to|\d|:root|html)/.test(list))
    .flatMap(each);

describe('the kit of screens and visuals', () => {
  it('reaches only a page made with it', () => {
    for (const source of ['<div class="kit">', "kit.line('#a', {})", '<b class="k-tag">x</b>'])
      expect(usesKit(source), source).toBe(true);
    for (const source of ['<div class="tabs field card">', '<h1>Kitchen</h1>', 'block-start'])
      expect(usesKit(source), source).toBe(false);
    const page = visualizationDocument('<h1>Mine</h1>', { theme: 'dark' });
    expect(page).not.toContain('--k-');
    expect(page).not.toContain('<script');
  });

  it('weighs one class a rule, so that a page has the last word and its reset none', () => {
    const all = [styles, pixels].flatMap(selectors);
    expect(all.length).toBeGreaterThan(200);
    for (const selector of all) {
      const [ids, classes, elements] = weight(selector);
      expect(ids, selector).toBe(0);
      expect(classes, selector).toBeLessThanOrEqual(1);
      expect(elements, selector).toBeLessThanOrEqual(1);
      // A name a page may well use for something of its own is the kit's inside `.kit` alone.
      const names = selector.match(/\.(?!kit\b|k-|v-)[a-z][\w-]*/g) ?? [];
      if (names.length) expect(selector, selector).toMatch(/\.kit\b|\.k-|\.v-/);
    }
    expect([styles, pixels].join('')).not.toContain('!important');
  });

  it("has the app's own tokens as theme.css has them", () => {
    const theme = readFileSync('src/lib/theme.css', 'utf8').replace(/\r/g, '');
    const [dark, light] = [
      theme.slice(theme.indexOf(':root {'), theme.indexOf(":root[data-theme='light']")),
      theme.slice(theme.indexOf(":root[data-theme='light']")),
    ];
    for (const [mode, sheet] of [
      ['dark', dark],
      ['light', light],
    ] as const)
      for (const [name, value] of Object.entries(kitTokens[mode]))
        expect(sheet, `${mode} ${name}`).toContain(`${name}: ${value};`);
    expect(Object.keys(kitTokens.light)).toEqual(Object.keys(kitTokens.dark));
  });

  // As in the list of chats: agents draw the same marks in a visual and in a screen.
  it('has what runs and what is over in the colors its reader has for them', () => {
    const { rows } = defaultAppearance;
    const said = (own: Partial<AppearanceSettings>, mode: 'dark' | 'light') => {
      const all = variables(kitVariables(shown(own, mode), 'visual'));
      return [all['--k-c-work'], all['--k-c-done']];
    };
    expect(said({}, 'dark')).toEqual(['#8ebdf5', '#7cdd93']);
    const colors = { ...rows.colors, work: 'pink', done: 'violet' } as const;
    expect(said({ rows: { ...rows, colors } }, 'dark')).toEqual(['#f79cd0', '#aa94fd']);
    for (const [name, value] of [
      ['.light:where(.work)', 'c-work'],
      ['.light:where(.done)', 'c-done'],
      ['.k-led:where(.going)', 'c-work'],
      ['.k-led:where(.done)', 'c-done'],
      ['.k-block:where(.going)', 'c-work'],
    ]) {
      const rule = styles.split(`${name} {`)[1]?.split('}')[0];
      expect(rule, name).toContain(`var(--k-${value})`);
    }
  });

  it('says every value its sheets draw with', () => {
    const said = variables(kitVariables(shown(), 'screen'));
    const own = {
      values: { '--r3': 'var(--p)', '--fs': '12px' },
      pixels: true,
      lines: 'strong',
      still: true,
    };
    const arranged = variables(kitVariables({ ...shown(), own }, 'screen'));
    for (const [, name] of styles.matchAll(/var\((--(?:k-|c\d)[a-z0-9-]*)/g))
      expect(said, name).toHaveProperty([name]);
    for (const [, name] of pixels.matchAll(/var\((--k-[a-z0-9-]+)/g))
      if (!pixels.includes(`${name}:`)) expect(arranged, name).toHaveProperty([name]);
    expect(said['--k-edge']).toBe('transparent');
    expect(said).not.toHaveProperty(['--k-p']);
    expect(arranged).toMatchObject({
      '--k-r3': 'var(--k-p)',
      '--k-fs': '12px',
      '--k-p': '1.333px',
      '--k-edge': arranged['--k-border'],
      '--k-breath': '0s',
    });
  });

  it('takes the theme, the letters, the sizes and the corners chosen', () => {
    const light = variables(kitVariables(shown({}, 'light'), 'visual'));
    expect(light['--k-edge']).toBe(light['--k-border']);
    expect(light['--k-raised']).toBe('#ffffff');
    expect(light['--c1']).toBe('#257de0');
    const sizes = { interface: 15, chat: 28, code: 12.5 };
    const fonts = { interface: 'Verdana</style>', chat: 'Georgia', code: '' };
    const mine = shown({ themes: { dark: 'midnight', light: 'paper' }, corners: 0, sizes, fonts });
    const visual = kitVariables(mine, 'visual');
    expect(visual).not.toContain('<');
    const values = variables(visual);
    expect(values['--k-accent']).toBe('#7cc4ff');
    expect(values['--k-r2']).toBe('0px');
    expect(values['--k-pill']).toBe('0px');
    // The frame of a visual shows twice as large here, and its text as large as the window's.
    expect(values['--k-fs']).toBe('7.5px');
    expect(variables(kitVariables(mine, 'screen'))['--k-fs']).toBe('13px');
    expect(values['--k-ui']).toMatch(/^"Verdana/);
  });

  it('comes with a page before the look of its reader and its own source', async () => {
    const source = '<main class="kit"><k-icon name="play"></k-icon></main>';
    const kit = await kitHead(source, inPixels);
    const look = { theme: 'dark' as const, rules: ':root{--k-fs:13px}', kit };
    for (const page of [
      visualizationDocument(source, look),
      screenDocument(source, 'token', screen, look),
    ]) {
      const order = [
        '<style></style>',
        'window.kit=(',
        '<style id="studio-look">',
        '<body>',
        'class="kit"',
      ].map((part) => page.indexOf(part));
      expect(order.every((at) => at > 0)).toBe(true);
      expect(order).toEqual([...order].sort((a, b) => a - b));
    }
    expect(kit.match(/<\/?script>/g)).toHaveLength(2);
    expect(kit.match(/<\/?style>/g)).toHaveLength(2);
    // It is a script as it stands, whose names stay its own.
    const script = /<script>([\s\S]*)<\/script>/.exec(kit)![1];
    expect(() => new Function(script)).not.toThrow();
    expect(script).not.toMatch(/^export /m);
    // Icons go only to a page that names some.
    expect(kit).toContain('"play":');
    expect(await kitHead('<main class="kit"></main>')).not.toContain('"play":');
    // Another look brings none of that again.
    expect(screenTheme('token', look)).not.toHaveProperty('kit');
  });

  it('changes a page made with it as whatever it draws with changes, its text too', () => {
    const [plain, made] = ['<h1>Mine</h1>', '<main class="kit"></main>'];
    const usual = shown();
    const larger = shown({ sizes: { ...defaultAppearance.sizes, interface: 15 } });
    expect(frameKey(larger, 'visual', plain)).toBe(frameKey(usual, 'visual', plain));
    expect(frameKey(larger, 'visual', made)).not.toBe(frameKey(usual, 'visual', made));
  });

  it('has each icon in lines, and most in pixels too', () => {
    expect(Object.keys(icons).length).toBeGreaterThan(150);
    for (const [name, dots] of Object.entries(inPixels)) {
      expect(icons, name).toHaveProperty([name]);
      expect(atob(dots), name).toHaveLength(72);
    }
    for (const lines of Object.values(icons)) expect(lines).toMatch(/^(<[a-z]+ [^<>]*\/>)+$/);
  });
});

describe('what an agent reads of it', () => {
  const read = readFileSync('src-tauri/core/src/screens/tools.rs', 'utf8');
  const told = /macro_rules! page_kit \{[^"]*"((?:\\.|[^"\\])*)"/
    .exec(read)![1]
    .replace(/\\"/g, '"');
  const script = readFileSync('src/lib/kit/kit.js', 'utf8');

  it('names parts and drawings there are', () => {
    const [parts, drawings] = told.split(' kit draws data into an element');
    const named = [...parts.matchAll(/\b([kv]-[a-z-]+)/g)].map(([, name]) => name);
    expect(named.length).toBeGreaterThan(12);
    for (const name of named)
      expect(name === 'k-icon' ? script : styles, name).toContain(
        name === 'k-icon' ? name : `.${name}`,
      );
    const controls = /controls ([^;]*);/.exec(parts)![1].replace(/\([^)]*\)/g, '');
    for (const name of controls.split(/, (?:and )?| and /))
      expect(styles, name).toMatch(
        new RegExp(`:where\\(\\.kit\\) (?::is\\([^)]*)?\\.${name.trim()}\\b`),
      );
    const drawn = [...drawings.matchAll(/([a-z]+)\((?:el, )?\{/g)].map(([, name]) => name);
    expect(new Set(drawn).size).toBeGreaterThanOrEqual(12);
    const made = script.slice(script.lastIndexOf('return {'));
    for (const name of drawn) expect(made, name).toMatch(new RegExp(`^\\s+${name},$`, 'm'));
  });

  it('is short: it goes with every request of a chat that has the tools', () => {
    expect(told.length).toBeLessThan(2100);
  });
});

describe('its drawings', () => {
  it('have round numbers beside them', () => {
    expect(ticks(0, 36, 2)).toEqual([0, 20]);
    expect(ticks(0, 9.9, 2)).toEqual([0, 5]);
    expect(ticks(-4, 4, 4)).toEqual([-4, -2, 0, 2, 4]);
    expect(ticks(0, 0.3, 3)).toEqual([0, 0.1, 0.2, 0.3]);
    expect(ticks(5, 5)).toEqual([5]);
  });

  it('go straight, in a calm curve, or in steps of the look drawn in pixels', () => {
    const points: [number, number][] = [
      [0, 10],
      [30, 4],
      [60, 10],
    ];
    expect(through([], true)).toBe('');
    expect(through(points, false)).toBe('M0 10L30 4L60 10');
    // It turns where the values do, and never goes beyond them.
    expect(through(points, true)).toBe('M0 10C10 10 20 4 30 4C40 4 50 10 60 10');
    const steps = through(points, true, 4 / 3);
    expect(steps).toMatch(/^M0 10\.67([HV][\d.]+)+$/);
    for (const [, at] of steps.matchAll(/V([\d.]+)/g))
      expect(Math.abs((Number(at) * 3) / 4 - Math.round((Number(at) * 3) / 4))).toBeLessThan(0.01);
  });

  it('lay sizes out over the whole of a box, the largest first', () => {
    const items = [
      { name: 'Logs', v: 6 },
      { name: 'Photos', v: 38 },
      { name: 'Nothing', v: 0 },
      { name: 'Site', v: 2 },
      { name: 'Backups', v: 9 },
    ];
    const laid = squarify(items, 400, 128);
    expect(laid.map(({ name }) => name)).toEqual(['Photos', 'Backups', 'Logs', 'Site']);
    const area = laid.reduce((sum, { w, h }) => sum + w * h, 0);
    expect(area).toBeCloseTo(400 * 128, 3);
    for (const { x, y, w, h } of laid) {
      expect(x + w).toBeLessThanOrEqual(400.001);
      expect(y + h).toBeLessThanOrEqual(128.001);
    }
  });

  it('name as many of their places as have room', () => {
    const hours = Array.from({ length: 24 }, (_, i) => `${i}:00`);
    expect(everyOf(hours, 2000)).toBe(1);
    expect(everyOf(hours, 480)).toBe(3);
    expect(everyOf(hours, 100)).toBeGreaterThanOrEqual(12);
    expect(everyOf(['Mon', 'Tue', 'Wed'], 300)).toBe(1);
  });
});
