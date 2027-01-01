// The app's own colour maths and themes (src/lib/colors.ts, themes.ts, theme.css of Agent Studio), so that a colour
// picked here becomes what it would become there. Made by tools/make.mjs.
const THEME = (() => {
// Colour maths for themes (themes.ts) and the colour picker. A colour is sRGB with channels from
// 0 to 255, as theme.css writes them.
const white = { r: 255, g: 255, b: 255 };
const black = { r: 0, g: 0, b: 0 };
const clamp = (value, low, high) => Math.min(high, Math.max(low, value));
/** Reads `#abc`, `#aabbcc` (with or without the #) and `rgb(1 2 3)` or `rgb(1, 2, 3)`. */
function parseColor(text) {
    const value = text.trim().toLowerCase();
    const hex = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/.exec(value)?.[1];
    if (hex) {
        const full = hex.length === 3 ? [...hex].map((digit) => digit + digit).join('') : hex;
        const number = parseInt(full, 16);
        return { r: number >> 16, g: (number >> 8) & 255, b: number & 255 };
    }
    const channels = /^rgb\(\s*(\d{1,3})[\s,]+(\d{1,3})[\s,]+(\d{1,3})\s*\)$/.exec(value);
    if (!channels)
        return;
    const [r, g, b] = channels.slice(1).map(Number);
    return r <= 255 && g <= 255 && b <= 255 ? { r, g, b } : undefined;
}
const toHex = ({ r, g, b }) => '#' +
    [r, g, b]
        .map((channel) => clamp(Math.round(channel), 0, 255).toString(16).padStart(2, '0'))
        .join('');
/** `share` of `to` in `from`, as `color-mix(in srgb, …)` mixes them. */
const mix = (from, to, share) => ({
    r: from.r + (to.r - from.r) * share,
    g: from.g + (to.g - from.g) * share,
    b: from.b + (to.b - from.b) * share,
});
/** The colour at an opacity, as theme.css writes one. */
function withAlpha(color, alpha) {
    const [r, g, b] = [color.r, color.g, color.b].map((channel) => clamp(Math.round(channel), 0, 255));
    return `rgb(${r} ${g} ${b} / ${Number(clamp(alpha, 0, 1).toFixed(3))})`;
}
const linear = (channel) => {
    const value = clamp(channel, 0, 255) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
};
const encoded = (value) => 255 * (value <= 0.0031308 ? value * 12.92 : 1.055 * value ** (1 / 2.4) - 0.055);
/** WCAG relative luminance, from 0 (black) to 1 (white). */
const luminance = ({ r, g, b }) => 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
/** WCAG contrast, from 1 (the same) to 21 (black on white). */
function contrast(one, other) {
    const [light, dark] = [luminance(one), luminance(other)].sort((a, b) => b - a);
    return (light + 0.05) / (dark + 0.05);
}
function toHsv({ r, g, b }) {
    const [red, green, blue] = [r / 255, g / 255, b / 255];
    const high = Math.max(red, green, blue);
    const range = high - Math.min(red, green, blue);
    const sixth = range === 0
        ? 0
        : high === red
            ? (green - blue) / range
            : high === green
                ? (blue - red) / range + 2
                : (red - green) / range + 4;
    return { h: (sixth * 60 + 360) % 360, s: high === 0 ? 0 : range / high, v: high };
}
function fromHsv({ h, s, v }) {
    const channel = (offset) => {
        const at = (offset + h / 60) % 6;
        return 255 * (v - v * s * Math.max(0, Math.min(at, 4 - at, 1)));
    };
    return { r: channel(5), g: channel(3), b: channel(1) };
}
// Björn Ottosson's OKLab.
function toOklab(color) {
    const [r, g, b] = [linear(color.r), linear(color.g), linear(color.b)];
    const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    return {
        l: 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        a: 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        b: 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    };
}
function toOklch(color) {
    const { l, a, b } = toOklab(color);
    return { l, c: Math.hypot(a, b), h: ((Math.atan2(b, a) * 180) / Math.PI + 360) % 360 };
}
function channels({ l, c, h }) {
    const angle = (h * Math.PI) / 180;
    const [a, b] = [c * Math.cos(angle), c * Math.sin(angle)];
    const long = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
    const medium = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
    const short = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
    return [
        4.0767416621 * long - 3.3077115913 * medium + 0.2309699292 * short,
        -1.2684380046 * long + 2.6097574011 * medium - 0.3413193965 * short,
        -0.0041960863 * long - 0.7034186147 * medium + 1.707614701 * short,
    ];
}
/** The sRGB colour, with as much of its chroma as a screen can show at that lightness and hue. */
function fromOklch(color) {
    const l = clamp(color.l, 0, 1);
    const shown = (c) => channels({ ...color, l, c }).every((value) => value > -0.0005 && value < 1.0005);
    let c = color.c;
    if (!shown(c)) {
        let [low, high] = [0, c];
        for (let step = 0; step < 24; step++) {
            const middle = (low + high) / 2;
            if (shown(middle))
                low = middle;
            else
                high = middle;
        }
        c = low;
    }
    const [r, g, b] = channels({ ...color, l, c }).map((value) => encoded(clamp(value, 0, 1)));
    return { r, g, b };
}
/** How different two colours look: 0 is the same, about 0.02 just noticeable. */
function difference(one, other) {
    const [a, b] = [toOklab(one), toOklab(other)];
    return Math.hypot(a.l - b.l, a.a - b.a, a.b - b.b);
}
const lowest = (color, grounds) => Math.min(...grounds.map((ground) => contrast(color, ground)));
/**
 * The colour itself when it reads on every ground at `ratio`, else the nearest lightness of its
 * hue that does, or black or white when none does.
 */
function readable(color, grounds, ratio) {
    if (lowest(color, grounds) >= ratio)
        return color;
    const ground = grounds.reduce((sum, each) => sum + luminance(each), 0) / grounds.length;
    // Where black and white read equally well.
    const end = ground < 0.179 ? white : black;
    const start = toOklch(color);
    const at = (share) => 
    // Rounded as it is written, so what is checked is what shows.
    parseColor(toHex(share >= 1
        ? end
        : fromOklch({ ...start, l: start.l + ((end === white ? 1 : 0) - start.l) * share })));
    let [low, high] = [0, 1];
    for (let step = 0; step < 16; step++) {
        const middle = (low + high) / 2;
        if (lowest(at(middle), grounds) >= ratio)
            high = middle;
        else
            low = middle;
    }
    return at(high);
}
/**
 * Text for a filled control: white where it reads, else a near-black of the fill's own hue. On the
 * few fills between the two, white, which reads better there than its contrast says.
 */
function inkOn(fill) {
    if (contrast(white, fill) >= 4.5)
        return white;
    const { c, h } = toOklch(fill);
    const ink = fromOklch({ l: 0.23, c: Math.min(c * 0.5, 0.05), h });
    return contrast(ink, fill) >= 4.5 || contrast(white, fill) < 3.5 ? ink : white;
}

/** What the app begins with. */
const defaultTheme = { dark: 'leaf-dark', light: 'leaf-light' };
/** The looks theme.css holds whole, which write nothing over it. Releases before 2.0.6 began with them. */
const sheetTheme = { dark: 'graphite', light: 'paper' };
const preset = (id, name, mode, [background, text, accent], others = {}) => ({ id, name, mode, colors: { accent, background, text, ...others } });
/** The built-in themes: Agent Studio's own, then well-known editor palettes by their authors. */
const presets = [
    // The ground of Graphite under a clear green, with a blue and that green for what a reply's time went to.
    preset('leaf-dark', 'Leaf Dark', 'dark', ['#111113', '#ececee', '#7cdd93'], {
        sidebar: '#0c0c0e',
        model: '#5296ee',
        commands: '#7cdd93',
    }),
    preset('graphite', 'Graphite', 'dark', ['#111113', '#ececee', '#c4e88c'], {
        sidebar: '#0c0c0e',
    }),
    preset('black', 'Black', 'dark', ['#000000', '#ededf0', '#c4e88c'], {
        sidebar: '#000000',
        surface: '#0b0b0d',
        code: '#08080a',
    }),
    preset('midnight', 'Midnight', 'dark', ['#0e1320', '#e3e9f5', '#7cc4ff'], {
        sidebar: '#0a0e18',
    }),
    preset('github-dark', 'GitHub Dark', 'dark', ['#0d1117', '#e6edf3', '#58a6ff'], {
        sidebar: '#010409',
        surface: '#151b23',
        success: '#3fb950',
        warning: '#d29922',
        danger: '#f85149',
        info: '#58a6ff',
        keyword: '#ff7b72',
        string: '#a5d6ff',
        number: '#79c0ff',
        title: '#d2a8ff',
        type: '#ffa657',
        comment: '#8b949e',
    }),
    preset('one-dark', 'One Dark', 'dark', ['#282c34', '#c5cad3', '#61afef'], {
        sidebar: '#21252b',
        code: '#21252b',
        success: '#98c379',
        warning: '#e5c07b',
        danger: '#e06c75',
        info: '#61afef',
        keyword: '#c678dd',
        string: '#98c379',
        number: '#d19a66',
        title: '#61afef',
        type: '#e5c07b',
        comment: '#7f848e',
    }),
    preset('tokyo-night', 'Tokyo Night', 'dark', ['#1a1b26', '#c0caf5', '#7aa2f7'], {
        sidebar: '#16161e',
        code: '#16161e',
        success: '#9ece6a',
        warning: '#e0af68',
        danger: '#f7768e',
        info: '#7dcfff',
        keyword: '#bb9af7',
        string: '#9ece6a',
        number: '#ff9e64',
        title: '#7aa2f7',
        type: '#2ac3de',
        comment: '#6b75a3',
    }),
    preset('catppuccin-mocha', 'Catppuccin Mocha', 'dark', ['#1e1e2e', '#cdd6f4', '#cba6f7'], {
        sidebar: '#181825',
        code: '#181825',
        success: '#a6e3a1',
        warning: '#f9e2af',
        danger: '#f38ba8',
        info: '#89b4fa',
        keyword: '#cba6f7',
        string: '#a6e3a1',
        number: '#fab387',
        title: '#89b4fa',
        type: '#f9e2af',
        comment: '#9399b2',
    }),
    preset('dracula', 'Dracula', 'dark', ['#282a36', '#f8f8f2', '#bd93f9'], {
        sidebar: '#21222c',
        code: '#21222c',
        success: '#50fa7b',
        warning: '#ffb86c',
        danger: '#ff6e6e',
        info: '#8be9fd',
        keyword: '#ff79c6',
        string: '#f1fa8c',
        number: '#bd93f9',
        title: '#50fa7b',
        type: '#8be9fd',
        comment: '#7c8bbd',
    }),
    preset('nord', 'Nord', 'dark', ['#2e3440', '#eceff4', '#88c0d0'], {
        sidebar: '#292e39',
        code: '#292e39',
        success: '#a3be8c',
        warning: '#ebcb8b',
        danger: '#e08d95',
        info: '#81a1c1',
        keyword: '#81a1c1',
        string: '#a3be8c',
        number: '#c8a3c1',
        title: '#88c0d0',
        type: '#8fbcbb',
        comment: '#8490a8',
    }),
    preset('rose-pine', 'Rosé Pine', 'dark', ['#191724', '#e0def4', '#c4a7e7'], {
        sidebar: '#16141f',
        surface: '#1f1d2e',
        code: '#16141f',
        success: '#9ccfd8',
        warning: '#f6c177',
        danger: '#eb6f92',
        info: '#c4a7e7',
        keyword: '#5fa8c4',
        string: '#f6c177',
        number: '#ebbcba',
        title: '#ebbcba',
        type: '#9ccfd8',
        comment: '#908caa',
    }),
    preset('gruvbox-dark', 'Gruvbox Dark', 'dark', ['#282828', '#ebdbb2', '#fabd2f'], {
        sidebar: '#1d2021',
        code: '#1d2021',
        success: '#b8bb26',
        warning: '#fabd2f',
        danger: '#fb6a57',
        info: '#83a598',
        keyword: '#fb6a57',
        string: '#b8bb26',
        number: '#d3869b',
        title: '#8ec07c',
        type: '#fabd2f',
        comment: '#a39485',
    }),
    preset('everforest-dark', 'Everforest Dark', 'dark', ['#2d353b', '#d3c6aa', '#a7c080'], {
        sidebar: '#232a2e',
        code: '#232a2e',
        success: '#a7c080',
        warning: '#dbbc7f',
        danger: '#e67e80',
        info: '#7fbbb3',
        keyword: '#e67e80',
        string: '#a7c080',
        number: '#d699b6',
        title: '#83c092',
        type: '#dbbc7f',
        comment: '#96a39b',
    }),
    preset('solarized-dark', 'Solarized Dark', 'dark', ['#002b36', '#a9b7b7', '#2aa198'], {
        sidebar: '#00212b',
        code: '#00212b',
        success: '#95a810',
        warning: '#c99a0b',
        danger: '#f0655f',
        info: '#3d9fe4',
        keyword: '#95a810',
        string: '#2fb5ab',
        number: '#e368a5',
        title: '#3d9fe4',
        type: '#c99a0b',
        comment: '#728c95',
    }),
    preset('leaf-light', 'Leaf Light', 'light', ['#ffffff', '#18181b', '#1d8749'], {
        sidebar: '#f6f6f7',
        model: '#2a75d8',
        commands: '#1f8a4b',
    }),
    preset('paper', 'Paper', 'light', ['#ffffff', '#18181b', '#bde37c'], { sidebar: '#f6f6f7' }),
    preset('sepia', 'Sepia', 'light', ['#f8f1e3', '#3b2f22', '#a85f2a'], {
        sidebar: '#efe6d3',
        code: '#f1e8d6',
    }),
    preset('github-light', 'GitHub Light', 'light', ['#ffffff', '#1f2328', '#0969da'], {
        sidebar: '#f6f8fa',
        code: '#f6f8fa',
        success: '#1a7f37',
        warning: '#9a6700',
        danger: '#cf222e',
        info: '#0969da',
        keyword: '#cf222e',
        string: '#0a3069',
        number: '#0550ae',
        title: '#6639ba',
        type: '#953800',
        comment: '#6e7781',
    }),
    preset('one-light', 'One Light', 'light', ['#fafafa', '#383a42', '#3568d8'], {
        sidebar: '#f0f0f1',
        code: '#f0f0f1',
        success: '#357f34',
        warning: '#956600',
        danger: '#d2402f',
        info: '#3568d8',
        keyword: '#a626a4',
        string: '#357f34',
        number: '#986801',
        title: '#3568d8',
        type: '#956600',
        comment: '#83858c',
    }),
    preset('catppuccin-latte', 'Catppuccin Latte', 'light', ['#eff1f5', '#4c4f69', '#8839ef'], {
        sidebar: '#e6e9ef',
        code: '#e6e9ef',
        success: '#2f7f1e',
        warning: '#a35f00',
        danger: '#d20f39',
        info: '#1e66f5',
        keyword: '#8839ef',
        string: '#2f7f1e',
        number: '#c04a00',
        title: '#1e66f5',
        type: '#a35f00',
        comment: '#7c7f93',
    }),
    preset('rose-pine-dawn', 'Rosé Pine Dawn', 'light', ['#faf4ed', '#464261', '#286983'], {
        sidebar: '#f2e9e1',
        code: '#f4ece4',
        success: '#2f7482',
        warning: '#a3650d',
        danger: '#a8526a',
        info: '#7b6297',
        keyword: '#286983',
        string: '#a3650d',
        number: '#b25a55',
        title: '#b25a55',
        type: '#2f7482',
        comment: '#797593',
    }),
    preset('gruvbox-light', 'Gruvbox Light', 'light', ['#fbf1c7', '#3c3836', '#af3a03'], {
        sidebar: '#f2e5bc',
        code: '#f2e5bc',
        success: '#6d690c',
        warning: '#95600c',
        danger: '#9d0006',
        info: '#076678',
        keyword: '#9d0006',
        string: '#6d690c',
        number: '#8f3f71',
        title: '#38694a',
        type: '#95600c',
        comment: '#7c6f64',
    }),
    preset('everforest-light', 'Everforest Light', 'light', ['#fdf6e3', '#4f5b62', '#627b00'], {
        sidebar: '#f4f0d9',
        code: '#f4f0d9',
        success: '#627b00',
        warning: '#a06800',
        danger: '#d03a38',
        info: '#2577a8',
        keyword: '#d03a38',
        string: '#627b00',
        number: '#b34b93',
        title: '#24825a',
        type: '#a06800',
        comment: '#7b8876',
    }),
    preset('solarized-light', 'Solarized Light', 'light', ['#fdf6e3', '#4b6068', '#1c74b3'], {
        sidebar: '#eee8d5',
        code: '#f4edda',
        success: '#637200',
        warning: '#8d6a00',
        danger: '#cb2a27',
        info: '#1c74b3',
        keyword: '#637200',
        string: '#1b7a73',
        number: '#c42c78',
        title: '#1c74b3',
        type: '#8d6a00',
        comment: '#748488',
    }),
];
const presetsById = new Map(presets.map((theme) => [theme.id, theme]));
const presetTheme = (id) => (id ? presetsById.get(id) : undefined);
/** Accents to start from, the app's own first, as bright or as deep as each look carries them. */
const accents = {
    dark: [
        { name: 'Lime', color: '#c4e88c' },
        { name: 'Green', color: '#7cdd93' },
        { name: 'Teal', color: '#5fd3cf' },
        { name: 'Blue', color: '#71b2fb' },
        { name: 'Violet', color: '#aa94fd' },
        { name: 'Pink', color: '#f79cd0' },
        { name: 'Red', color: '#fb8276' },
        { name: 'Orange', color: '#fca864' },
        { name: 'Yellow', color: '#eed469' },
        { name: 'Silver', color: '#ced2db' },
    ],
    light: [
        { name: 'Lime', color: '#bde37c' },
        { name: 'Green', color: '#1b9247' },
        { name: 'Teal', color: '#048c89' },
        { name: 'Blue', color: '#0075d2' },
        { name: 'Violet', color: '#7850da' },
        { name: 'Pink', color: '#cd3f9b' },
        { name: 'Red', color: '#d73431' },
        { name: 'Orange', color: '#ce7005' },
        { name: 'Yellow', color: '#f2c94c' },
        { name: 'Ink', color: '#33363d' },
    ],
};
// How much of the text colour each neutral holds over the background, and how opaque the text
// colour is in lines and washes, as theme.css draws the two built-in looks.
const neutrals = {
    dark: {
        surface: 0.023,
        raised: 0.05,
        high: 0.085,
        overlay: 0.041,
        inverse: 1,
        prose: 0.92,
        secondary: 0.748,
        muted: 0.565,
        faint: 0.392,
        comment: 0.5,
        codeText: 0.93,
        paceMuted: 0.645,
        overhead: 0.495,
        unknown: 0.265,
        rest: 0.32,
        even: 0.195,
        hover: 0.05,
        active: 0.08,
        selected: 0.075,
        border: 0.08,
        strong: 0.128,
        borderHover: 0.21,
        input: 0.03,
        inlineCode: 0.07,
        track: 0.08,
        unmeasured: 0.1,
        scrollbar: 0.1,
        scrollbarHover: 0.2,
    },
    light: {
        surface: 0,
        raised: 0.048,
        high: 0.091,
        overlay: 0,
        inverse: 1,
        prose: 0.935,
        secondary: 0.831,
        muted: 0.641,
        faint: 0.424,
        comment: 0.506,
        codeText: 0.935,
        paceMuted: 0.494,
        overhead: 0.494,
        unknown: 0.234,
        rest: 0.27,
        even: 0.163,
        hover: 0.044,
        active: 0.077,
        selected: 0.066,
        border: 0.093,
        strong: 0.143,
        borderHover: 0.264,
        input: 0,
        inlineCode: 0.055,
        track: 0.088,
        unmeasured: 0.132,
        scrollbar: 0.176,
        scrollbarHover: 0.33,
    },
};
/**
 * theme.css's own status, syntax and series colours, which a theme keeps until it names its own.
 * themes.test.ts holds them equal to that file.
 */
const baseColors = {
    dark: {
        '--success': '#7ed6a2',
        '--warning': '#f2bd6b',
        '--danger': '#f4877d',
        '--info': '#8ebdf5',
        '--pace-good': '#9bdc86',
        '--pace-steady': '#8ec8fb',
        '--pace-watch': '#f5c877',
        '--pace-danger': '#f89f95',
        '--syntax-keyword': '#d0a8f0',
        '--syntax-string': '#b9df86',
        '--syntax-number': '#f0b77e',
        '--syntax-title': '#8fc0f6',
        '--syntax-type': '#7fd3c3',
        '--time-model': '#3987e5',
        '--time-work': '#199e70',
        '--viz-1': '#c4e88c',
        '--viz-2': '#85cfc4',
        '--viz-3': '#ebb57c',
        '--viz-4': '#b9a6e6',
        '--viz-5': '#e5a1b1',
        '--viz-6': '#8fbdf0',
    },
    light: {
        '--success': '#00783d',
        '--warning': '#a35200',
        '--danger': '#c22d27',
        '--info': '#2764c9',
        '--pace-good': '#007c3f',
        '--pace-steady': '#2764c9',
        '--pace-watch': '#a75600',
        '--pace-danger': '#c8332b',
        '--syntax-keyword': '#8a3fd1',
        '--syntax-string': '#377610',
        '--syntax-number': '#a84e00',
        '--syntax-title': '#1965ca',
        '--syntax-type': '#007470',
        '--time-model': '#2a78d6',
        '--time-work': '#1baf7a',
        '--viz-1': '#5f9a1f',
        '--viz-2': '#178f82',
        '--viz-3': '#d27a22',
        '--viz-4': '#7657c4',
        '--viz-5': '#cc4a6e',
        '--viz-6': '#3478d0',
    },
};
const rgb = (color) => parseColor(color);
const isDark = (colors) => luminance(rgb(colors.background)) < 0.179;
/**
 * The tokens a theme's colours become. The main colours decide the neutrals, in the proportions
 * theme.css draws them, and everything tinted by the accent; a colour the theme names wins over
 * the one worked out for it. Text stays readable whatever was picked (4.5:1, and 3:1 for a colour
 * named for one kind of text), so no choice can hide the controls that change it back.
 */
function themeLook(theme) {
    const { colors } = theme;
    const background = rgb(colors.background);
    const dark = isDark(colors);
    const base = dark ? 'dark' : 'light';
    const text = readable(rgb(colors.text), [background], 4.5);
    const step = neutrals[base];
    const k = theme.contrast ?? 0;
    // Text levels move towards the text colour, surfaces and lines apart from the background.
    const level = (share) => (k >= 0 ? share + (1 - share) * k * 0.6 : share * (1 + k * 0.3));
    const layer = (share) => share * (k >= 0 ? 1 + k : 1 + k * 0.7);
    const line = (alpha) => alpha * (k >= 0 ? 1 + k * 1.6 : 1 + k * 0.6);
    const over = (share) => mix(background, text, share);
    const wash = (alpha) => withAlpha(text, line(alpha));
    /** A colour the theme names, kept readable where it is drawn. */
    const own = (key, grounds = [background]) => colors[key] ? readable(rgb(colors[key]), grounds, 3) : undefined;
    // Below the background: darker, or lighter where nothing is darker than black.
    const below = (share) => dark
        ? luminance(background) < 0.002
            ? over(share * 0.13)
            : mix(background, black, share)
        : over(share * 0.135);
    // The sidebar holds the same text as the rest, so it stays light or dark enough for it.
    let sidebar = colors.sidebar ? rgb(colors.sidebar) : below(0.28);
    for (let left = 12; left > 0 && contrast(text, sidebar) < 4.5; left--)
        sidebar = mix(sidebar, background, 0.25);
    const surface = colors.surface ? rgb(colors.surface) : over(layer(step.surface));
    // Cards a theme colours itself carry the layers above them.
    const above = (share) => colors.surface ? mix(surface, text, layer(share) * 0.75) : over(layer(share));
    const raised = above(step.raised);
    const high = above(step.high);
    const overlay = colors.surface ? surface : over(layer(step.overlay));
    const code = colors.code ? rgb(colors.code) : below(0.28);
    const grounds = [background, sidebar, surface, raised];
    const secondary = own('secondary') ?? readable(over(level(step.secondary)), grounds, 4.5);
    const muted = own('muted', [background, sidebar]) ?? readable(over(level(step.muted)), grounds, 4.5);
    const faint = readable(over(level(step.faint)), [background], 2.6);
    // The greyest that still reads on the sidebar, and never brighter than the muted text.
    const quiet = readable(mix(muted, faint, 0.47), [sidebar], Math.min(4.5, contrast(muted, sidebar)));
    const border = colors.border ? rgb(colors.border) : undefined;
    const accent = rgb(colors.accent);
    const { l, c, h } = toOklch(accent);
    // A pale accent darkened for a light ground gains the chroma a deeper colour can carry.
    const deeper = (onto, ratio) => {
        const color = readable(accent, onto, ratio);
        if (dark || toHex(color) === toHex(accent))
            return color;
        const tone = toOklch(color);
        const gain = 1 + Math.min(0.3, Math.max(0, l - tone.l) * 1.5);
        return readable(fromOklch({ ...tone, c: c * gain, h }), onto, ratio);
    };
    const strong = deeper([background], 3);
    /** `onto`, and each of them under a wash of `color`, as what is chosen or tells of a status lies on. */
    const washed = (onto, color, alpha) => [
        ...onto,
        ...onto.map((ground) => mix(ground, color, alpha)),
    ];
    const chosenOn = washed(grounds, strong, dark ? 0.1 : 0.12);
    const accentText = dark
        ? readable(mix(accent, white, 0.12), chosenOn, 4.5)
        : deeper(chosenOn, 4.6);
    // The same as it is pointed at, on the stronger wash that has then.
    const pointedOn = washed([background, sidebar, surface], strong, dark ? 0.16 : 0.2);
    const pointedText = readable(mix(accentText, text, 0.3), pointedOn, 4.5);
    // What tints behind and around text: on a light ground, the darker accent keeps it visible.
    const ring = dark ? strong : accentText;
    const tokens = {};
    const set = (name, color) => (tokens[name] = toHex(color));
    set('--bg', background);
    set('--bg-sidebar', sidebar);
    set('--surface-1', surface);
    set('--surface-2', raised);
    set('--surface-3', high);
    set('--surface-overlay', overlay);
    set('--surface-sunken', below(0.27));
    set('--surface-inverse', text);
    tokens['--hover'] = wash(step.hover);
    tokens['--active'] = wash(step.active);
    tokens['--selected'] = wash(step.selected);
    tokens['--input-bg'] = dark ? wash(step.input) : toHex(mix(background, white, 0.5));
    tokens['--border'] = border ? toHex(border) : wash(step.border);
    tokens['--border-strong'] = border ? toHex(mix(border, text, 0.08)) : wash(step.strong);
    tokens['--border-hover'] = border ? toHex(mix(border, text, 0.2)) : wash(step.borderHover);
    set('--text', text);
    set('--text-prose', readable(over(level(step.prose)), [background], 4.5));
    set('--text-secondary', secondary);
    set('--text-muted', muted);
    set('--text-faint', faint);
    set('--text-quiet', quiet);
    set('--text-inverse', background);
    set('--accent', accent);
    set('--accent-hover', fromOklch({ l: l + (dark ? 0.035 : -0.045), c: c * (dark ? 0.8 : 1.06), h }));
    set('--accent-fg', inkOn(accent));
    set('--accent-strong', strong);
    set('--accent-text', accentText);
    set('--accent-text-hover', pointedText);
    tokens['--accent-soft'] = withAlpha(strong, dark ? 0.1 : 0.12);
    tokens['--accent-soft-hover'] = withAlpha(strong, dark ? 0.16 : 0.2);
    tokens['--accent-border'] = withAlpha(ring, dark ? 0.34 : 0.42);
    tokens['--focus-ring'] = withAlpha(ring, 0.7);
    tokens['--focus-glow'] = withAlpha(strong, dark ? 0.14 : 0.22);
    tokens['--selection'] = withAlpha(strong, 0.28);
    // Status colours stay theme.css's until the theme names its own or they stop being readable.
    const defaults = baseColors[base];
    const pages = [background, sidebar, surface];
    /** `color` as text on each of `onto`, and on a wash of itself over those of `under`. */
    const told = (color, onto, under, alpha) => {
        let shown = color;
        // The wash goes with the colour, which that hardly moves again.
        for (let turn = 0; turn < 3; turn++)
            shown = readable(color, [...onto, ...washed(under, shown, alpha)], 4.5);
        return shown;
    };
    const status = (key, name) => {
        const chosen = own(key);
        const color = chosen ?? told(rgb(defaults[name]), [raised], pages, dark ? 0.12 : 0.1);
        const changed = !!chosen || toHex(color) !== defaults[name];
        if (changed)
            set(name, color);
        return { color, changed };
    };
    const success = status('success', '--success');
    const warning = status('warning', '--warning');
    const danger = status('danger', '--danger');
    const info = status('info', '--info');
    /**
      * The same in code, which stands on a ground of its own: each reads there, and neither ground says
      * anything of the other.
      */
    const coded = (key, name, alpha) => {
        const color = own(key, [code]) ?? told(rgb(defaults[name]), [], [code], alpha);
        return { color, changed: toHex(color) !== defaults[name] };
    };
    const added = coded('success', '--success', 0.1);
    const removed = coded('danger', '--danger', dark ? 0.1 : 0.08);
    const hunk = coded('info', '--info', dark ? 0.08 : 0.07);
    if (added.changed) {
        set('--code-success', added.color);
        tokens['--diff-add-bg'] = withAlpha(added.color, 0.1);
        const line = mix(added.color, text, dark ? 0.48 : 0.36);
        set('--diff-add-text', readable(line, washed([code], added.color, 0.1), 4.5));
    }
    if (removed.changed) {
        set('--code-danger', removed.color);
        tokens['--diff-remove-bg'] = withAlpha(removed.color, dark ? 0.1 : 0.08);
        const lost = washed([code], removed.color, dark ? 0.1 : 0.08);
        set('--diff-remove-text', readable(mix(removed.color, text, dark ? 0.5 : 0.3), lost, 4.5));
        set('--syntax-deletion', readable(removed.color, lost, 4.5));
    }
    if (hunk.changed) {
        tokens['--diff-hunk-bg'] = withAlpha(hunk.color, dark ? 0.08 : 0.07);
        const line = washed([code], hunk.color, dark ? 0.08 : 0.07);
        set('--diff-hunk-text', readable(mix(hunk.color, text, 0.3), line, 4.5));
    }
    // A limit's pace has the colors of the statuses. It is told in small words too, so they read as well
    // as any text does, also in the row one points at.
    const lit = mix(overlay, text, line(step.active));
    const pace = (name, status) => {
        const usual = status.changed ? status.color : rgb(defaults[name]);
        const color = readable(usual, [...grounds, lit], 4.5);
        if (toHex(color) !== defaults[name])
            set(name, color);
    };
    pace('--pace-good', success);
    pace('--pace-steady', info);
    pace('--pace-watch', warning);
    pace('--pace-danger', danger);
    if (success.changed) {
        tokens['--success-soft'] = withAlpha(success.color, dark ? 0.12 : 0.1);
    }
    if (warning.changed) {
        tokens['--warning-soft'] = withAlpha(warning.color, dark ? 0.12 : 0.1);
        tokens['--warning-border'] = withAlpha(warning.color, dark ? 0.3 : 0.32);
    }
    // What Ctrl+F finds in a chat, and the match its reader is at, under text that stays readable.
    const found = warning.changed ? warning.color : rgb(dark ? '#f2bd6b' : '#d97706');
    let share = 0.5;
    while (share > 0.25 && contrast(text, mix(background, found, share)) < 4.5)
        share -= 0.05;
    tokens['--find-match'] = withAlpha(found, share * 0.4);
    tokens['--find-current'] = withAlpha(found, share);
    if (danger.changed) {
        tokens['--danger-soft'] = withAlpha(danger.color, dark ? 0.11 : 0.08);
        tokens['--danger-border'] = withAlpha(danger.color, dark ? 0.32 : 0.3);
        // A filled button under white text.
        const solid = readable(danger.color, [white], 4.5);
        set('--danger-solid', solid);
        const tone = toOklch(solid);
        // Darker as it is pointed at, in the dark too: its text reads by no more than it needs.
        set('--danger-solid-hover', fromOklch({ ...tone, l: tone.l - 0.05 }));
    }
    if (info.changed) {
        tokens['--info-soft'] = withAlpha(info.color, dark ? 0.12 : 0.1);
    }
    set('--pace-muted', readable(over(level(step.paceMuted)), [background], 3));
    tokens['--meter-track'] = wash(step.track);
    tokens['--meter-unmeasured'] = wash(step.unmeasured);
    tokens['--quota-share-stripe'] = withAlpha(dark ? below(0.16) : background, dark ? 0.6 : 0.68);
    // What a reply's time went to: the model and its commands.
    const spent = (key, name) => {
        const color = own(key) ?? rgb(defaults[name]);
        if (toHex(color) !== defaults[name])
            set(name, color);
        return toHex(color);
    };
    const model = spent('model', '--time-model');
    const commands = spent('commands', '--time-work');
    set('--time-overhead', over(step.overhead));
    set('--time-unknown', over(step.unknown));
    set('--chart-rest', over(step.rest));
    set('--chart-even', over(step.even));
    set('--code-bg', code);
    tokens['--code-inline-bg'] = wash(step.inlineCode);
    // Code stands on its own ground, and in a change on the washes of what was added and taken out.
    const lines = [
        code,
        mix(code, added.color, 0.1),
        mix(code, removed.color, dark ? 0.1 : 0.08),
        mix(code, hunk.color, dark ? 0.08 : 0.07),
    ];
    set('--code-text', readable(over(level(step.codeText)), lines, 4.5));
    const comment = own('comment', [code]) ?? readable(over(level(step.comment)), lines, 4.5);
    set('--syntax-comment', comment);
    const syntax = (key, name) => {
        const color = own(key, [code]) ?? readable(rgb(defaults[name]), lines, 4.5);
        if (toHex(color) !== defaults[name])
            set(name, color);
        return toHex(color);
    };
    const keyword = syntax('keyword', '--syntax-keyword');
    const string = syntax('string', '--syntax-string');
    const number = syntax('number', '--syntax-number');
    const title = syntax('title', '--syntax-title');
    const type = syntax('type', '--syntax-type');
    tokens['--scrollbar'] = wash(step.scrollbar);
    tokens['--scrollbar-hover'] = wash(step.scrollbarHover);
    const bubble = colors.bubble ? rgb(colors.bubble) : raised;
    if (colors.bubble) {
        set('--bubble-bg', bubble);
        set('--bubble-text', contrast(text, bubble) >= 4.5 ? text : inkOn(bubble));
        tokens['--bubble-border'] = withAlpha(contrast(white, bubble) > 4.5 ? white : black, 0.1);
    }
    // A chart's first series is the accent. The series it looks like takes the accent theme.css
    // gives the first one, so six series stay six colours.
    set('--viz-1', strong);
    const series = ['--viz-2', '--viz-3', '--viz-4', '--viz-5', '--viz-6'].map((name) => ({
        name,
        apart: difference(strong, rgb(defaults[name])),
    }));
    const nearest = series.reduce((a, b) => (b.apart < a.apart ? b : a));
    if (nearest.apart < difference(strong, rgb(defaults['--viz-1'])) && nearest.apart < 0.1)
        tokens[nearest.name] = defaults['--viz-1'];
    return {
        base,
        tokens,
        shown: {
            accent: toHex(accent),
            background: toHex(background),
            text: toHex(text),
            sidebar: toHex(sidebar),
            surface: toHex(surface),
            border: border ? toHex(border) : toHex(mix(background, text, line(step.border))),
            bubble: toHex(bubble),
            secondary: toHex(secondary),
            muted: toHex(muted),
            success: toHex(success.color),
            warning: toHex(warning.color),
            danger: toHex(danger.color),
            info: toHex(info.color),
            code: toHex(code),
            keyword,
            string,
            number,
            title,
            type,
            comment: toHex(comment),
            model,
            commands,
        },
    };
}
/** A theme's look, with theme.css's own for the two themes it holds whole. */
function lookOf(theme) {
    const look = themeLook(theme);
    return theme.id === sheetTheme[theme.mode] ? { ...look, tokens: {} } : look;
}

const base = {
 "dark": {
  "--bg": "#111113",
  "--bg-sidebar": "#0c0c0e",
  "--surface-1": "#161618",
  "--surface-2": "#1c1c1f",
  "--surface-3": "#232327",
  "--surface-overlay": "#1a1a1d",
  "--surface-sunken": "#0c0c0d",
  "--surface-inverse": "#ededf0",
  "--hover": "rgb(255 255 255 / 0.05)",
  "--active": "rgb(255 255 255 / 0.08)",
  "--selected": "rgb(255 255 255 / 0.075)",
  "--input-bg": "rgb(255 255 255 / 0.03)",
  "--border": "rgb(255 255 255 / 0.075)",
  "--border-strong": "rgb(255 255 255 / 0.12)",
  "--border-hover": "rgb(255 255 255 / 0.2)",
  "--text": "#ececee",
  "--text-prose": "#dadade",
  "--text-secondary": "#b4b4bb",
  "--text-muted": "#8b8b94",
  "--text-faint": "#65656e",
  "--text-quiet": "#797982",
  "--text-inverse": "#111113",
  "--bubble-bg": "var(--surface-2)",
  "--bubble-text": "var(--text)",
  "--bubble-border": "var(--border)",
  "--accent": "#c4e88c",
  "--accent-hover": "#d5f0aa",
  "--accent-fg": "#172107",
  "--accent-strong": "#c4e88c",
  "--accent-text": "#cbeb99",
  "--accent-text-hover": "#d5ebb3",
  "--accent-soft": "rgb(196 232 140 / 0.1)",
  "--accent-soft-hover": "rgb(196 232 140 / 0.16)",
  "--accent-border": "rgb(196 232 140 / 0.34)",
  "--focus-ring": "rgb(196 232 140 / 0.7)",
  "--focus-glow": "rgb(196 232 140 / 0.14)",
  "--selection": "rgb(196 232 140 / 0.28)",
  "--success": "#7ed6a2",
  "--success-soft": "rgb(126 214 162 / 0.12)",
  "--warning": "#f2bd6b",
  "--warning-soft": "rgb(242 189 107 / 0.12)",
  "--warning-border": "rgb(242 189 107 / 0.3)",
  "--danger": "#f4877d",
  "--danger-soft": "rgb(244 135 125 / 0.11)",
  "--danger-border": "rgb(244 135 125 / 0.32)",
  "--danger-solid": "#d44239",
  "--danger-solid-hover": "#c2302a",
  "--on-solid": "#ffffff",
  "--info": "#8ebdf5",
  "--info-soft": "rgb(142 189 245 / 0.12)",
  "--notification": "#e5484d",
  "--pace-good": "#9bdc86",
  "--pace-steady": "#8ec8fb",
  "--pace-watch": "#f5c877",
  "--pace-danger": "#f89f95",
  "--pace-muted": "#9d9da6",
  "--meter-track": "rgb(255 255 255 / 0.08)",
  "--meter-unmeasured": "rgb(255 255 255 / 0.1)",
  "--quota-share-stripe": "rgb(14 14 16 / 0.6)",
  "--time-model": "#3987e5",
  "--time-work": "#199e70",
  "--time-hold": "#d95926",
  "--time-overhead": "#7c7c86",
  "--time-unknown": "#4a4a52",
  "--chart-opus": "#e58236",
  "--chart-fable": "#e470bf",
  "--chart-sonnet": "#7f57c1",
  "--chart-haiku": "#7ce4a8",
  "--chart-mythos": "#906b01",
  "--chart-astra": "#3fa7ed",
  "--chart-sol": "#ffc64a",
  "--chart-luna": "#c5d0f3",
  "--chart-terra": "#8ba67a",
  "--chart-gpt": "#138184",
  "--chart-gemini": "#0150fb",
  "--chart-rest": "#55555e",
  "--chart-one": "#3987e5",
  "--chart-less": "#3987e5",
  "--chart-more": "#d95926",
  "--chart-even": "#3a3a41",
  "--code-bg": "#0c0c0e",
  "--code-inline-bg": "rgb(255 255 255 / 0.07)",
  "--code-text": "#dcdce0",
  "--code-success": "#7ed6a2",
  "--code-danger": "#f4877d",
  "--syntax-comment": "#848590",
  "--syntax-keyword": "#d0a8f0",
  "--syntax-string": "#b9df86",
  "--syntax-number": "#f0b77e",
  "--syntax-title": "#8fc0f6",
  "--syntax-type": "#7fd3c3",
  "--syntax-deletion": "#f59d96",
  "--diff-add-bg": "rgb(126 214 162 / 0.1)",
  "--diff-add-text": "#b3e6c4",
  "--diff-remove-bg": "rgb(244 135 125 / 0.1)",
  "--diff-remove-text": "#f3bdb7",
  "--diff-hunk-bg": "rgb(142 189 245 / 0.08)",
  "--diff-hunk-text": "#a9c6e8",
  "--shadow-sm": "0 1px 2px rgb(0 0 0 / 0.35)",
  "--shadow-md": "0 6px 16px rgb(0 0 0 / 0.28), 0 1px 3px rgb(0 0 0 / 0.24)",
  "--shadow-lg": "0 18px 48px rgb(0 0 0 / 0.46), 0 2px 8px rgb(0 0 0 / 0.26)",
  "--shadow-xl": "0 28px 90px rgb(0 0 0 / 0.58), 0 4px 16px rgb(0 0 0 / 0.3)",
  "--shine": "inset 0 1px 0 rgb(255 255 255 / 0.25)",
  "--backdrop": "rgb(5 5 7 / 0.62)",
  "--scrollbar": "rgb(255 255 255 / 0.1)",
  "--scrollbar-hover": "rgb(255 255 255 / 0.2)",
  "--provider-ink-mix": "100%",
  "--model-opus": "#dda987",
  "--model-sonnet": "#b3a6f2",
  "--model-fable": "#eba2bd",
  "--model-haiku": "#9fd5a9",
  "--model-mythos": "#e3cb7b",
  "--model-astra": "#8fd3e8",
  "--model-sol": "#f0c46b",
  "--model-luna": "#c3cde0",
  "--model-terra": "#b6c98a",
  "--model-flash": "#f2d56b",
  "--model-pro": "#8fb6f2",
  "--model-neon": "#f59a86",
  "--model-carbon": "#d3cabb",
  "--model-hydrogen": "#84dcd2",
  "--model-argon": "#cda5ee",
  "--account-red": "#fb8276",
  "--account-orange": "#fca864",
  "--account-yellow": "#eed469",
  "--account-green": "#7cdd93",
  "--account-teal": "#5fd3cf",
  "--account-blue": "#71b2fb",
  "--account-violet": "#aa94fd",
  "--account-pink": "#f79cd0",
  "--account-brown": "#c5a482",
  "--account-gray": "#abb1be",
  "--viz-1": "#c4e88c",
  "--viz-2": "#85cfc4",
  "--viz-3": "#ebb57c",
  "--viz-4": "#b9a6e6",
  "--viz-5": "#e5a1b1",
  "--viz-6": "#8fbdf0"
 },
 "light": {
  "--bg": "#ffffff",
  "--bg-sidebar": "#f6f6f7",
  "--surface-1": "#ffffff",
  "--surface-2": "#f4f4f5",
  "--surface-3": "#eaeaec",
  "--surface-overlay": "#ffffff",
  "--surface-sunken": "#f7f7f8",
  "--surface-inverse": "#18181b",
  "--hover": "rgb(0 0 0 / 0.04)",
  "--active": "rgb(0 0 0 / 0.07)",
  "--selected": "rgb(0 0 0 / 0.06)",
  "--input-bg": "#ffffff",
  "--border": "rgb(0 0 0 / 0.085)",
  "--border-strong": "rgb(0 0 0 / 0.13)",
  "--border-hover": "rgb(0 0 0 / 0.24)",
  "--text": "#18181b",
  "--text-prose": "#27272a",
  "--text-secondary": "#3f3f46",
  "--text-muted": "#6b6b76",
  "--text-faint": "#9d9da7",
  "--text-quiet": "#70707b",
  "--text-inverse": "#ffffff",
  "--bubble-bg": "var(--surface-2)",
  "--bubble-text": "var(--text)",
  "--bubble-border": "var(--border)",
  "--accent": "#bde37c",
  "--accent-hover": "#acd862",
  "--accent-fg": "#1b2c06",
  "--accent-strong": "#6ba32a",
  "--accent-text": "#49770d",
  "--accent-text-hover": "#3a5b11",
  "--accent-soft": "rgb(132 204 22 / 0.12)",
  "--accent-soft-hover": "rgb(132 204 22 / 0.2)",
  "--accent-border": "rgb(77 124 15 / 0.42)",
  "--focus-ring": "rgb(77 124 15 / 0.7)",
  "--focus-glow": "rgb(132 204 22 / 0.22)",
  "--selection": "rgb(132 204 22 / 0.28)",
  "--success": "#00783d",
  "--success-soft": "rgb(29 138 75 / 0.1)",
  "--warning": "#a35200",
  "--warning-soft": "rgb(217 119 6 / 0.1)",
  "--warning-border": "rgb(217 119 6 / 0.32)",
  "--danger": "#c22d27",
  "--danger-soft": "rgb(220 38 38 / 0.08)",
  "--danger-border": "rgb(220 38 38 / 0.3)",
  "--danger-solid": "#db3931",
  "--danger-solid-hover": "#c22f27",
  "--on-solid": "#ffffff",
  "--info": "#2764c9",
  "--info-soft": "rgb(39 100 201 / 0.1)",
  "--notification": "#e5484d",
  "--pace-good": "#007c3f",
  "--pace-steady": "#2764c9",
  "--pace-watch": "#a75600",
  "--pace-danger": "#c8332b",
  "--pace-muted": "#8d8d97",
  "--meter-track": "rgb(0 0 0 / 0.08)",
  "--meter-unmeasured": "rgb(0 0 0 / 0.12)",
  "--quota-share-stripe": "rgb(255 255 255 / 0.68)",
  "--time-model": "#2a78d6",
  "--time-work": "#1baf7a",
  "--time-hold": "#eb6834",
  "--time-overhead": "#8d8d97",
  "--time-unknown": "#c9c9cf",
  "--chart-opus": "#bb654a",
  "--chart-fable": "#8b196c",
  "--chart-sonnet": "#875bc4",
  "--chart-haiku": "#3bb17e",
  "--chart-mythos": "#836200",
  "--chart-astra": "#035394",
  "--chart-sol": "#c39700",
  "--chart-luna": "#939dbe",
  "--chart-terra": "#3d552d",
  "--chart-gpt": "#068486",
  "--chart-gemini": "#088cfd",
  "--chart-rest": "#bebec7",
  "--chart-one": "#2a78d6",
  "--chart-less": "#2a78d6",
  "--chart-more": "#d4581f",
  "--chart-even": "#d8d8de",
  "--code-bg": "#f6f6f8",
  "--code-inline-bg": "rgb(0 0 0 / 0.05)",
  "--code-text": "#27272a",
  "--code-success": "#00783d",
  "--code-danger": "#c22d27",
  "--syntax-comment": "#696873",
  "--syntax-keyword": "#8a3fd1",
  "--syntax-string": "#377610",
  "--syntax-number": "#a84e00",
  "--syntax-title": "#1965ca",
  "--syntax-type": "#007470",
  "--syntax-deletion": "#bf382b",
  "--diff-add-bg": "rgb(22 163 74 / 0.1)",
  "--diff-add-text": "#17603a",
  "--diff-remove-bg": "rgb(220 38 38 / 0.08)",
  "--diff-remove-text": "#9a1f1f",
  "--diff-hunk-bg": "rgb(39 100 201 / 0.07)",
  "--diff-hunk-text": "#2c5596",
  "--shadow-sm": "0 1px 2px rgb(0 0 0 / 0.06)",
  "--shadow-md": "0 4px 14px rgb(0 0 0 / 0.07), 0 1px 3px rgb(0 0 0 / 0.06)",
  "--shadow-lg": "0 16px 44px rgb(0 0 0 / 0.12), 0 2px 8px rgb(0 0 0 / 0.06)",
  "--shadow-xl": "0 24px 70px rgb(0 0 0 / 0.18), 0 4px 16px rgb(0 0 0 / 0.08)",
  "--shine": "inset 0 1px 0 rgb(255 255 255 / 0.25)",
  "--backdrop": "rgb(24 24 27 / 0.32)",
  "--scrollbar": "rgb(0 0 0 / 0.16)",
  "--scrollbar-hover": "rgb(0 0 0 / 0.3)",
  "--provider-ink-mix": "58%",
  "--model-opus": "#dda987",
  "--model-sonnet": "#b3a6f2",
  "--model-fable": "#eba2bd",
  "--model-haiku": "#9fd5a9",
  "--model-mythos": "#e3cb7b",
  "--model-astra": "#8fd3e8",
  "--model-sol": "#f0c46b",
  "--model-luna": "#c3cde0",
  "--model-terra": "#b6c98a",
  "--model-flash": "#f2d56b",
  "--model-pro": "#8fb6f2",
  "--model-neon": "#f59a86",
  "--model-carbon": "#d3cabb",
  "--model-hydrogen": "#84dcd2",
  "--model-argon": "#cda5ee",
  "--account-red": "#d73431",
  "--account-orange": "#ce7005",
  "--account-yellow": "#a98f00",
  "--account-green": "#1b9247",
  "--account-teal": "#048c89",
  "--account-blue": "#0075d2",
  "--account-violet": "#7850da",
  "--account-pink": "#cd3f9b",
  "--account-brown": "#84613b",
  "--account-gray": "#6d7584",
  "--viz-1": "#5f9a1f",
  "--viz-2": "#178f82",
  "--viz-3": "#d27a22",
  "--viz-4": "#7657c4",
  "--viz-5": "#cc4a6e",
  "--viz-6": "#3478d0"
 }
};
const art = {"--art-opus-0":"#4a1f2e","--art-opus-1":"#c8744a","--art-opus-2":"#f0b58a","--art-opus-3":"#7a3b1f","--art-opus-4":"#fbe3c8","--art-sonnet-0":"#2e2a6b","--art-sonnet-1":"#b3a6f2","--art-sonnet-2":"#6d5bd0","--art-sonnet-3":"#f0a5c8","--art-fable-0":"#6b1d3f","--art-fable-1":"#d45a8a","--art-fable-2":"#f6b38e","--art-fable-3":"#eba2bd","--art-fable-4":"#fde0ea","--art-haiku-0":"#e3f5e6","--art-haiku-1":"#f2b8c6","--art-haiku-2":"#9fd5a9","--art-haiku-3":"#3f8f6b","--art-mythos-0":"#1c1a3a","--art-mythos-1":"#e3cb7b","--art-mythos-2":"#8a6a1f","--art-mythos-3":"#b8433a","--art-astra-0":"#8fd3e8","--art-astra-1":"#0f2340","--art-astra-2":"#e0f6fc","--art-astra-3":"#9b8cf0","--art-sol-0":"#fff1c9","--art-sol-1":"#f0c46b","--art-sol-2":"#e0762f","--art-sol-3":"#8a2a14","--art-luna-0":"#1a2033","--art-luna-1":"#4d5a7a","--art-luna-2":"#c3cde0","--art-luna-3":"#f2f5fb","--art-terra-0":"#e9e0c0","--art-terra-1":"#c47a4a","--art-terra-2":"#b6c98a","--art-terra-3":"#5f7a3a","--art-terra-4":"#4a3522","--art-gpt-0":"#173d36","--art-gpt-1":"#3a8a78","--art-gpt-2":"#b9ddcc","--art-gpt-3":"#e8f6f0","--art-flash-0":"#f2d56b","--art-flash-1":"#2a2418","--art-flash-2":"#d99a2b","--art-pro-0":"#142a5c","--art-pro-1":"#8fb6f2","--art-pro-2":"#e2ecfd","--art-pro-3":"#2b4f9e","--art-pro-4":"#5a86dc","--art-neon-0":"#170f2b","--art-neon-1":"#5e1c55","--art-neon-2":"#ff5a4d","--art-neon-3":"#ffe2b8","--art-neon-4":"#ffab2e","--art-carbon-0":"#ece5d7","--art-carbon-1":"#211f21","--art-carbon-2":"#5b5857","--art-carbon-3":"#aaa59d","--art-hydrogen-0":"#2fb4a9","--art-hydrogen-1":"#0c3a45","--art-hydrogen-2":"#f2fffc","--art-hydrogen-3":"#a8ede2","--art-argon-0":"#3a1a6e","--art-argon-1":"#7a3fd6","--art-argon-2":"#c79bf5","--art-argon-3":"#f6e8ff","--art-gemini-0":"#25305e","--art-gemini-1":"#a9bff0","--art-gemini-2":"#e6a8d8","--art-gemini-3":"#f4f0ff"};
return { presets, presetTheme, accents, lookOf, themeLook, base, art, parseColor, toHex, mix, contrast, luminance, readable };
})();
