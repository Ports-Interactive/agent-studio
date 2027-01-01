// A look and a behavior: everything that can be arranged, as one plain object. The proposal's own is DEFAULT; every
// other look and every change of the reader's is only what differs from it. Choosing a look leaves `do` and `keys` alone.

const DEFAULT = {
  // A theme for the dark and one for the light, each with whatever colors the reader changed in it.
  mode: 'dark', dark: { theme: 'leaf-dark', contrast: 0, colors: {} }, light: { theme: 'leaf-light', contrast: 0, colors: {} },
  // An empty name follows: the letters of the drawing, the chat those of the window.
  font: '', chatFont: '', codeFont: '', text: 13, chatText: 14, codeText: 11, leading: 1.65, ligatures: false, zoom: 1,
  corners: 'round', lines: 'soft', density: 'normal', frame: 'inset', motion: 'calm',
  side: { at: 'left', kind: 'list', width: 284, group: 'project', past: 'both', find: 'field', lights: true }, lists: ['chats', 'history', 'screens', 'flows'],
  row: { lines: 1, print: true, account: true, plan: true, time: true, subs: 'all', wire: true, way: clone_(WAY_FIRST) },
  top: { tabs: true },
  head: ['pr', 'archive', 'more', 'panel'], headProject: true,
  chat: { width: 'normal', mine: 'bubble', marks: 'print', work: 'read', live: 'card', thoughts: 'plain', folds: 'steps', strip: true },
  composer: 'tall', tools: ['plus', 'templates'], engine: 'one', limits: 'line', fable: 'always',
  panel: { open: true, at: 'right', width: 400, high: 320, made: { width: 400, high: 320 } }, tabs: ['work', 'changes', 'context', 'results', 'details'], tiles: ['context', 'limits', 'time', 'changes'],
  now: { kind: 'columns', computer: true, accounts: true, feed: true },
  foot: ['meters', 'usage', 'gap', 'settings'],
  game: 0,
  do: { found: true, plus: true, opened: true, anywhere: true, enter: 'send', working: 'after', digits: true, start: 'last', away: 'next', row: 'same', pages: true, follow: 'end', pace: 'calm', answers: 'send', panel: 'each', ask: true, alerts: true, chime: false, peek: true },
  keys: {},
};
const clone = (o) => JSON.parse(JSON.stringify(o));
function merge(base, over) {
  const out = clone(base);
  for (const [k, v] of Object.entries(over || {})) out[k] = v && typeof v === 'object' && !Array.isArray(v) ? merge(out[k] || {}, v) : clone(v);
  return out;
}
/** Only what differs from the proposal's own. */
function differs(cfg, base = DEFAULT) {
  const out = {};
  for (const k of Object.keys(cfg)) {
    if (JSON.stringify(cfg[k]) === JSON.stringify(base[k])) continue;
    out[k] = cfg[k] && typeof cfg[k] === 'object' && !Array.isArray(cfg[k]) ? differs(cfg[k], base[k] || {}) : cfg[k];
  }
  return out;
}

const LOOKS = [
  { id: 'studio', name: 'Studio', cfg: {} },
  { id: 'light', name: 'Light', cfg: { mode: 'light' } },
  { id: 'lime', name: 'Lime', cfg: { dark: { theme: 'graphite' }, light: { theme: 'paper' } } },
  { id: 'mint', name: 'Mint', cfg: { dark: { colors: { model: '#7cdd93', commands: '#5296ee' } }, light: { colors: { model: '#1d8749', commands: '#2a75d8' } }, row: { way: { work: ['full', 'sweep'], colors: { work: 'green', name: 'mint', sweep: 'aqua', done: 'blue' } } } } },
  { id: 'focus', name: 'Focus', cfg: { side: { kind: 'rail' }, top: { tabs: false }, panel: { open: false }, limits: 'ring', chat: { width: 'narrow', work: 'line', live: 'line', thoughts: 'hidden', strip: false }, chatText: 15, chatFont: 'Source Serif 4', lines: 'none' } },
  { id: 'control', name: 'Control room', cfg: { dark: { theme: 'midnight' }, density: 'compact', row: { lines: 2 }, side: { width: 310, group: 'state' }, limits: 'bars', frame: 'full', corners: 'subtle', lines: 'strong', chat: { work: 'all' } } },
  { id: 'pixels', name: 'Pixels', cfg: { game: 1 } },
  { id: 'terminal', name: 'Terminal', cfg: { game: 1, dark: { theme: 'black', colors: { accent: '#7cdd93' } }, font: 'JetBrains Mono', text: 12, chatText: 13, lines: 'strong', frame: 'full', density: 'compact', composer: 'line', chat: { mine: 'plain', marks: 'name' } } },
  { id: 'reading', name: 'Reading', cfg: { mode: 'light', light: { theme: 'sepia' }, chatFont: 'Source Serif 4', chatText: 16, density: 'roomy', chat: { width: 'narrow', work: 'line', live: 'line', thoughts: 'hidden', strip: false }, panel: { open: false }, lines: 'none' } },
  { id: 'before', name: 'As in 2.0', cfg: { side: { width: 236, find: 'field', lights: false }, lists: ['chats', 'flows', 'history', 'screens'], top: { tabs: false }, head: ['archive', 'snooze', 'pin', 'flow', 'fork', 'time', 'context', 'instructions'], tools: ['mode', 'fast', 'attach', 'templates'], engine: 'two', limits: 'bars', foot: ['meters', 'gauge', 'usage', 'accounts', 'settings', 'power'], chat: { marks: 'tile', work: 'steps', thoughts: 'grouped', strip: false }, panel: { open: false }, composer: 'tall' } },
];

const FONTS = ['Geist', 'Inter', 'Atkinson Hyperlegible Next', 'Source Serif 4', 'JetBrains Mono', 'Saira', 'Chakra Petch', 'Quantico'];
/** The letters a look has: those chosen, or the ones that go with how it is drawn. */
const fontOf = (cfg) => cfg.font || (cfg.game ? 'Saira' : 'Geist'), codeFontOf = (cfg) => cfg.codeFont || (cfg.game ? 'JetBrains Mono' : 'Geist Mono');
const fontStack = (name) => `'${name}', ${/Mono/.test(name) ? 'ui-monospace, Consolas, monospace' : /Serif/.test(name) ? 'Georgia, serif' : "'Geist', system-ui, sans-serif"}`;

const CORNERS = { square: 0, subtle: 0.5, round: 1, soft: 1.7 };
const WIDTHS = { narrow: 560, normal: 700, wide: 860, full: 4000 };
const ROWS = { compact: 26, normal: 31, roomy: 37 };

const darkOut = matchMedia('(prefers-color-scheme: dark)');
/** Whether a look is dark or light now, and the half of it that says how. */
const modeOf = (cfg) => (cfg.mode === 'system' ? (darkOut.matches ? 'dark' : 'light') : cfg.mode), paintOf = (cfg) => cfg[modeOf(cfg)];
const ownThemes = () => (S.opts.themes ||= store.get('themes') || []);
const themeNamed = (id, mode) => ownThemes().find((t) => t.id === id) || THEME.presetTheme(id) || THEME.presetTheme(DEFAULT[mode].theme);
/** The theme of a look, with the reader's own colors and contrast. */
function themeOf(cfg, mode = modeOf(cfg)) {
  const p = cfg[mode], first = themeNamed(p.theme, mode), changed = p.contrast || Object.keys(p.colors).length;
  return { ...first, id: changed ? 'own' : first.id, colors: { ...first.colors, ...p.colors }, contrast: (first.contrast || 0) + (p.contrast || 0) };
}
const kept = new Map();
/** The tokens a look becomes: the app's own, worked out by the app's own code. */
function varsOf(cfg, name = 'as') {
  const key = JSON.stringify([themeOf(cfg), cfg.font, cfg.chatFont, cfg.codeFont, cfg.text, cfg.chatText, cfg.codeText, cfg.leading, cfg.ligatures, cfg.corners, cfg.lines, cfg.density, cfg.chat.width, cfg.side.width, cfg.panel.width, cfg.panel.high, cfg.game, cfg.row.way, name]);
  if (kept.has(key)) return kept.get(key);
  if (kept.size > 400) kept.clear();
  const look = THEME.lookOf(themeOf(cfg)), t = { ...THEME.base[look.base], ...look.tokens }, r = CORNERS[cfg.corners] ?? 1, px = cfg.game >= 1;
  const strong = { none: 'transparent', soft: t['--border'], strong: t['--border-hover'] }[cfg.lines];
  const out = {
    ...t, '--line': strong, '--ui': fontStack(fontOf(cfg)), '--read': fontStack(cfg.chatFont || fontOf(cfg)), '--mono': `'${codeFontOf(cfg)}', ui-monospace, Consolas, monospace`, '--code-fs': cfg.codeText + 'px', '--leading': cfg.leading, '--liga': cfg.ligatures ? 'normal' : 'none',
    '--fs': cfg.text + 'px', '--fs-s': cfg.text - 1 + 'px', '--fs-xs': cfg.text - 2 + 'px', '--chat-fs': cfg.chatText + 'px',
    '--r1': 5 * r + 'px', '--r2': 8 * r + 'px', '--r3': 12 * r + 'px', '--r4': 16 * r + 'px', '--pill': r === 0 ? '0px' : r < 1 ? '4px' : '99px',
    '--row': ROWS[cfg.density] + 'px', '--air': { compact: 0.75, normal: 1, roomy: 1.25 }[cfg.density], '--chat-w': WIDTHS[cfg.chat.width] + 'px',
    '--side-w': cfg.side.width + 'px', '--panel-w': cfg.panel.width + 'px', '--panel-h': cfg.panel.high + 'px',
    '--dot': '99px', colorScheme: look.base,
  };
  // Drawn in pixels every corner goes in steps of one pixel (pixels.css).
  if (px) Object.assign(out, { '--r1': 'var(--p)', '--r2': 'var(--p)', '--r3': 'var(--p)', '--r4': 'var(--p)', '--pill': 'var(--p)', '--dot': '0px' });
  Object.assign(out, waysVars(cfg.row.way, look.base, look.shown));
  out.base = look.base;
  kept.set(key, out);
  return out;
}

// The pieces a bar can be made of. `in` names the bars they may stand in; what a press does stands in PRESS.
const PIECES = {
  pr: { name: 'Pull request', icon: 'git-pull-request', in: ['head'] },
  archive: { name: 'Move to history', icon: 'archive', in: ['head'] },
  snooze: { name: 'Snooze', icon: 'alarm-clock', in: ['head'] },
  pin: { name: 'Pin', icon: 'pin', in: ['head'] },
  flow: { name: 'Make a workflow', icon: 'workflow', in: ['head'] },
  fork: { name: 'Fork', icon: 'git-fork', in: ['head'] },
  time: { name: 'Time and cost', icon: 'clock', in: ['head', 'foot'] },
  context: { name: 'What the model reads', icon: 'book-open', in: ['head'] },
  instructions: { name: 'Instructions', icon: 'sliders-horizontal', in: ['head'] },
  find: { name: 'Find in chat', icon: 'search', in: ['head'] },
  more: { name: 'More', icon: 'ellipsis', in: ['head'] },
  panel: { name: 'Side panel', icon: 'panel-right', in: ['head'] },
  plus: { name: 'Add', icon: 'plus', in: ['tools'] },
  mode: { name: 'Plan first', icon: 'list-checks', in: ['tools'] },
  fast: { name: 'Fast', icon: 'zap', in: ['tools'] },
  attach: { name: 'Images', icon: 'paperclip', in: ['tools'] },
  templates: { name: 'Templates', icon: 'file-text', in: ['tools'] },
  compare: { name: 'Compare models', icon: 'columns-3', in: ['tools'] },
  branch: { name: 'Branch', icon: 'git-branch', in: ['tools'] },
  meters: { name: 'This computer', icon: 'cpu', in: ['foot'] },
  gauge: { name: 'Builds and reservations', icon: 'gauge', in: ['foot'] },
  usage: { name: 'Usage', icon: 'chart-column', in: ['foot'] },
  accounts: { name: 'Accounts', icon: 'plug', in: ['foot'] },
  settings: { name: 'Settings', icon: 'settings', in: ['foot'] },
  power: { name: 'Shut down when chats finish', icon: 'power', in: ['foot'] },
  customize: { name: 'Customize', icon: 'paintbrush', in: ['foot', 'head'] },
  gap: { name: 'Space', icon: 'minus', in: ['foot'] },
};
const TABS = { work: { name: 'Work', icon: 'activity' }, changes: { name: 'Changes', icon: 'file-pen' }, context: { name: 'Context', icon: 'database' }, results: { name: 'Results', icon: 'package' }, details: { name: 'Details', icon: 'info' } };
const LISTS = { chats: { name: 'Chats', icon: 'message-square' }, history: { name: 'History', icon: 'rotate-ccw-clock' }, screens: { name: 'Screens', icon: 'layout-dashboard' }, flows: { name: 'Workflows', icon: 'workflow' } };
const TILES = { context: { name: 'Context', icon: 'database' }, limits: { name: 'Limits', icon: 'gauge' }, time: { name: 'Time', icon: 'clock' }, changes: { name: 'Changes', icon: 'file-pen' } };

// What a key does. The names are those of the app; a key of the reader's own stands in `keys`.
const KEYS = { search: ['Search or run', 'Ctrl K'], new: ['New chat', 'Ctrl N'], now: ['Now', 'Ctrl 0'], back: ['Go back', 'Alt ←'], panel: ['Side panel', 'Ctrl B'], find: ['Find in chat', 'Ctrl F'], plan: ['Plan first', 'Shift Tab'], steer: ['Steer', 'Ctrl Enter'], next: ['Next chat', 'Alt ↓'], prev: ['Chat before', 'Alt ↑'], needs: ['Next that needs you', 'Alt N'], away: ['Move to history', 'Alt H'], close: ['Close the tab', 'Ctrl W'] };
const keyOf = (id) => own.keys[id] || KEYS[id][1];
